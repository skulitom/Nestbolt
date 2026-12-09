"""Fixed-angle compaction and contact-guided changes of separating faces."""
from collections import defaultdict
from copy import deepcopy
from dataclasses import dataclass
from math import cos, sin
from time import perf_counter

import numpy as np
import shapely
from scipy.optimize import linprog
from shapely.geometry import Polygon


def convex_pieces(polygon):
    if polygon.equals(polygon.convex_hull):
        return [polygon]
    pieces = list(shapely.constrained_delaunay_triangles(polygon).geoms)
    # Merging triangles reduces the number of artificial internal faces.
    for i in range(len(pieces) - 1, -1, -1):
        for j in range(i):
            merged = pieces[j].union(pieces[i])
            if merged.equals(merged.convex_hull):
                pieces[j] = merged
                pieces.pop(i)
                break
    return pieces


def vertices(part, placement, pieces):
    t = placement["transform"]
    angle = t["rotation_radians"]
    c, s = cos(angle), sin(angle)
    mirror = -1 if t["mirrored"] else 1
    rotation = np.array([[mirror*c, mirror*s], [-s, c]])
    return [p @ rotation + t["translation"] for p in pieces[part]]


@dataclass
class Contact:
    i: int
    j: int
    normals: np.ndarray
    gaps: np.ndarray

    def slacks(self, shifts):
        return self.gaps + self.normals @ (shifts[self.j] - shifts[self.i])


def make_contact(i, j, a, b, radius, clearance):
    if np.any(np.maximum(a.min(0) - b.max(0), b.min(0) - a.max(0)) > 2*radius + clearance):
        return None
    edges = np.vstack([np.roll(p, -1, axis=0) - p for p in (a, b)])
    normals = np.column_stack((-edges[:, 1], edges[:, 0]))
    normals /= np.linalg.norm(normals, axis=1)[:, None]
    both = np.vstack((normals, -normals))
    _, unique = np.unique(both.round(10), axis=0, return_index=True)
    axes = both[unique]
    gaps = (b @ axes.T).min(0) - (a @ axes.T).max(0) - clearance
    return Contact(i, j, axes, gaps)


class Model:
    def __init__(self, job, layout):
        stock, = job["stocks"]
        self.placements = layout["placements"]
        self.n = len(self.placements)
        # The pilot uses one rectangular sheet, finite legal angles and zero
        # spacing. Preserve original orientations, copy identities and units.
        if (len(layout["sheets"]) != 1 or stock["outline"] or stock["defects"]
                or job["mode"] != "all" or job["clearance"] != 0):
            raise ValueError("expected a one-sheet rectangular, zero-spacing all-parts job")
        pieces = {}
        for part in job["parts"]:
            polygons = [Polygon(g["outer"], g["holes"]) for g in part["geometry"]]
            pieces[part["id"]] = [np.array(p.exterior.coords[:-1]) for poly in polygons
                                  for p in convex_pieces(poly)]
        polys = [vertices(p["part_id"], p, pieces) for p in self.placements]
        self.radius = min(stock["width"], stock["height"]) * 0.12
        m, edge = stock["margins"], job["edge_clearance"]
        self.top = []
        self.bounds = []
        self.contacts = []
        for i, shapes in enumerate(polys):
            points = np.vstack(shapes)
            xmin, ymin = points.min(0)
            xmax, ymax = points.max(0)
            self.bounds.extend([
                (max(-self.radius, m["left"] + edge - xmin),
                 min(self.radius, stock["width"] - m["right"] - edge - xmax)),
                (max(-self.radius, m["bottom"] + edge - ymin),
                 min(self.radius, stock["height"] - m["top"] - edge - ymax))])
            self.top.append(ymax + m["top"] + edge)
            for j in range(i):
                for a in polys[j]:
                    for b in shapes:
                        contact = make_contact(j, i, a, b, self.radius, job["clearance"])
                        if contact is not None:
                            self.contacts.append(contact)
        self.bounds.append((0, stock["height"]))
        self.cost = np.zeros(2*self.n + 1)
        self.cost[-1] = 1

    def solve(self, faces, deadline):
        remaining = deadline - perf_counter()
        if remaining <= 0.03:
            return None
        matrix = np.zeros((self.n + len(faces), len(self.cost)))
        rhs = np.empty(len(matrix))
        for i, top in enumerate(self.top):
            matrix[i, 2*i+1] = 1
            matrix[i, -1] = -1
            rhs[i] = -top
        for row, (contact, face) in enumerate(zip(self.contacts, faces), self.n):
            normal = contact.normals[face]
            i, j = 2*contact.i, 2*contact.j
            matrix[row, i:i+2] = normal
            matrix[row, j:j+2] = -normal
            rhs[row] = contact.gaps[face]
        result = linprog(self.cost, A_ub=matrix, b_ub=rhs, bounds=self.bounds, method="highs",
                         options={"time_limit": max(0.001, deadline - perf_counter()),
                                  "primal_feasibility_tolerance": 1e-9})
        return result if result.success else None

    def alternatives(self, faces, solution):
        # Derivatives of minimum height w.r.t. pairwise separation. Accumulate
        # only pair constraints; a part touching the roof alone earns no vote.
        pressure = np.maximum(0, -solution.ineqlin.marginals[self.n:])
        shifts = solution.x[:-1].reshape(-1, 2)
        scores = np.zeros(self.n)
        groups = defaultdict(list)
        for idx, c in enumerate(self.contacts):
            groups[c.i, c.j].append(idx)
            scores[c.i] += pressure[idx]
            scores[c.j] += pressure[idx]
        selected = [int(i) for i in np.argsort(-scores, kind="stable")[:2] if scores[i] > 1e-8]
        rank = [{"part": self.placements[i]["part_id"], "copy": self.placements[i]["copy_index"],
                 "pressure": float(scores[i])} for i in selected]
        choices = []
        for idx in np.argsort(-pressure, kind="stable"):
            if pressure[idx] <= 1e-8:
                break
            c = self.contacts[idx]
            if c.i not in selected and c.j not in selected:
                continue
            slacks = c.slacks(shifts)
            for face in np.argsort(-slacks):
                if face == faces[idx]:
                    continue
                # Probe just beyond an alternative supporting face of this
                # convex-piece pair. Rechoose faces of the other pieces of the
                # same two physical parts in that direction, then solve jointly.
                step = max(1e-6, -slacks[face] + 1e-6)
                if step > 2*np.sqrt(2)*self.radius:
                    continue
                probe = c.normals[face]*step
                trial = faces.copy()
                for k in groups[c.i, c.j]:
                    other = self.contacts[k]
                    trial[k] = np.argmax(other.slacks(shifts) + other.normals @ probe)
                trial[idx] = face
                choices.append((step / pressure[idx], trial))
        choices.sort(key=lambda item: item[0])
        return rank, choices


def polish(job, initial, height, validate, deadline):
    """validate(layout) returns its independent metrics or None. Keep proven incumbents."""
    best = initial
    stats = {"solves": 0, "guided_trials": 0, "validated_guided_gains": 0,
             "rejected_by_validator": 0, "selected_parts": [], "slide_height": height}
    model = Model(job, initial)
    faces = np.array([np.argmax(c.gaps) for c in model.contacts], dtype=np.int32)
    seen = {faces.tobytes()}

    def offer(result):
        nonlocal best, height
        if result.fun >= height - 1e-7 or perf_counter() >= deadline:
            return False
        layout = deepcopy(initial)
        for part, shift in zip(layout["placements"], result.x[:-1].reshape(-1, 2), strict=True):
            origin = part["transform"]["translation"]
            part["transform"]["translation"] = list(origin + shift)
        metrics = validate(layout)
        if metrics is None:
            stats["rejected_by_validator"] += 1
            return False
        if metrics["last_sheet_used_height"] < height and perf_counter() < deadline:
            best, height = layout, metrics["last_sheet_used_height"]
            return True
        return False

    solution = model.solve(faces, deadline)
    stats["solves"] += 1
    if solution is None:
        return best, stats
    offer(solution)
    stats["slide_height"] = height
    while perf_counter() + 0.06 < deadline:
        rank, choices = model.alternatives(faces, solution)
        stats["selected_parts"].append(rank)
        for _, candidate in choices:
            if perf_counter() + 0.06 >= deadline:
                return best, stats
            signature = candidate.tobytes()
            if signature in seen:
                continue
            seen.add(signature)
            result = model.solve(candidate, deadline)
            stats["solves"] += 1
            stats["guided_trials"] += 1
            if result is not None and offer(result):
                stats["validated_guided_gains"] += 1
                faces, solution = candidate, result
                break
        else:
            break
    return best, stats
