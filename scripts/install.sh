#!/bin/sh
# Install the nestbolt command and the nestbolt-mcp server from a GitHub release:
#   curl -fsSL https://raw.githubusercontent.com/skulitom/Nestbolt/main/scripts/install.sh | sh
# NESTBOLT_VERSION=0.4.0 picks a release, NESTBOLT_INSTALL_DIR another folder.
# Everything is in functions, so a download cut short runs nothing.
set -eu

fail() {
  echo "nestbolt install: $*" >&2
  exit 1
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL -o "$2" "$1" || fail "cannot download $1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$2" "$1" || fail "cannot download $1"
  else
    fail "curl or wget is needed"
  fi
}

main() {
  releases=${NESTBOLT_RELEASES:-https://github.com/skulitom/Nestbolt/releases}
  dir=${NESTBOLT_INSTALL_DIR:-$HOME/.local/bin}
  case "$(uname -s) $(uname -m)" in
    "Linux x86_64") target=x86_64-unknown-linux-gnu ;;
    "Darwin arm64") target=aarch64-apple-darwin ;;
    *) fail "there is no build for $(uname -s) $(uname -m); build it from source, or use https://skulitom.github.io/Nestbolt/" ;;
  esac

  tmp=$(mktemp -d)
  staged=
  trap 'rm -rf "$tmp"; if [ -n "$staged" ]; then rm -f "$staged/.nestbolt.new" "$staged/.nestbolt-mcp.new"; fi' EXIT
  if [ -n "${NESTBOLT_VERSION:-}" ]; then
    fetch "$releases/download/v${NESTBOLT_VERSION#v}/SHA256SUMS" "$tmp/sums"
  else
    fetch "$releases/latest/download/SHA256SUMS" "$tmp/sums"
  fi
  # The checksum file also says which version this is.
  line=$(grep -E "^[0-9a-f]{64} [ *]nestbolt-v[0-9A-Za-z.-]+-$target\.tar\.gz\$" "$tmp/sums") ||
    fail "that release has no build for $target"
  want=${line%% *}
  file=${line#* ?}
  version=${file#nestbolt-v}
  version=${version%-"$target".tar.gz}

  echo "Downloading Nestbolt $version for $target"
  fetch "$releases/download/v$version/$file" "$tmp/archive"
  if command -v sha256sum >/dev/null 2>&1; then
    got=$(sha256sum "$tmp/archive")
  else
    got=$(shasum -a 256 "$tmp/archive")
  fi
  [ "${got%% *}" = "$want" ] || fail "the download does not match its checksum; nothing was installed"

  mkdir "$tmp/files"
  tar -xzf "$tmp/archive" -C "$tmp/files" nestbolt nestbolt-mcp || fail "the archive is incomplete; nothing was installed"
  mkdir -p "$dir"
  dir=$(cd "$dir" && pwd)
  staged=$dir
  for name in nestbolt nestbolt-mcp; do
    cp "$tmp/files/$name" "$dir/.$name.new"
  done
  # Tried from the final folder: some systems run nothing from the temporary one.
  "$dir/.nestbolt.new" --version >/dev/null ||
    fail "Nestbolt $version does not run on this system; nothing was installed. On Linux, v0.5.0 and later need glibc 2.28, earlier releases 2.43: build from source, or use https://skulitom.github.io/Nestbolt/"
  for name in nestbolt nestbolt-mcp; do
    # Renaming within the folder also replaces a server that is running.
    mv -f "$dir/.$name.new" "$dir/$name"
  done

  echo "Installed nestbolt and nestbolt-mcp $version in $dir"
  case ":$PATH:" in
    *":$dir:"*) ;;
    *)
      echo "That folder is not on your PATH. Add this line to your shell's startup file, then open a new terminal:"
      echo "  export PATH=\"$dir:\$PATH\""
      ;;
  esac
  echo "For Claude Code, use either the Nestbolt plugin (it needs the PATH) or:"
  echo "  claude mcp add --scope user nestbolt -- \"$dir/nestbolt-mcp\""
}

main
