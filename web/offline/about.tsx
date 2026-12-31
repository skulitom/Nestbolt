import { inWindow, Saved } from './window';
import { NAME } from '../src/language';

const DIALOG = 'about';

export function openAbout(event?: Event) {
  event?.preventDefault();
  (document.getElementById(DIALOG) as HTMLDialogElement).showModal();
}

/** A line below the app, and what the site keeps on pages of its own. */
export function About({ version, files }: { version: string; files: Record<string, string> }) {
  return (
    <div class="offline">
      Nestbolt {version}, in {inWindow ? 'a window' : 'one file'} that needs no network. Nesting LightBurn projects is a preview feature.{' '}
      <a href={`#${DIALOG}`} onClick={openAbout}>About {inWindow ? 'Nestbolt' : 'this file'}</a>
      {inWindow ? <Saved /> : null}
      <dialog id={DIALOG} aria-labelledby="about-title">
        <form method="dialog"><h2 id="about-title">Nestbolt {version}</h2><button>Close</button></form>
        {inWindow ? <>
          <p>Your drawings stay on this computer: Nestbolt sends nothing and loads nothing. Microsoft WebView2, which draws this window, sends Microsoft
            diagnostic data of its own (<a href="https://github.com/skulitom/Nestbolt/blob/main/docs/PRIVACY.md">privacy</a>). Links open in your browser and need a network.</p>
          <p><strong>Save</strong> keeps a project in this program, for you alone, in the folder <code>%LOCALAPPDATA%\Nestbolt</code>. Files you download go to your
            Downloads folder. A <strong>Project ZIP</strong> takes a project to another computer; <strong>Open ZIP</strong> opens it there.</p>
        </> : <>
          <p>Your drawings stay on this computer: this file sends nothing and loads nothing. The links in it open in a new tab and need a network.</p>
          <p><strong>Save</strong> keeps a project in this browser. Firefox finds it again only while this file keeps its name and its folder, so
            download a <strong>Project ZIP</strong> before you move, rename or replace the file. <strong>Open ZIP</strong> brings the project back in any browser.</p>
        </>}
        <h3>Drawings from a USB drive</h3>
        <p>Use <strong>Choose files</strong> to open several drawings at once. In browsers with a folder picker,
          <strong> Open DXF folder</strong> selects all DXFs directly in the job folder. Check the selection and
          choose an order file if needed. Subfolders are skipped. Files stay on this computer.</p>
        <p>After nesting, point at any detail and turn the wheel, or use <strong>+</strong> and <strong>−</strong> above the sheet.
          In a long list of sheets the wheel scrolls back up first: press <strong>+</strong> to zoom a sheet further down.
          Turn on <strong>Pan</strong> to drag the view without moving parts. Turn it off to edit.
          <strong> Fit sheet</strong> returns to the whole sheet.</p>
        <p>Select a part on the sheet or use <strong>Find part</strong>. Search for a filename
          and a copy number, such as <code>Bracket.dxf #2</code>. <strong>Rotate left</strong> and <strong>Rotate right</strong>
          turn that copy through the angles allowed in Parts. Press Escape to finish editing.
          Locked and already-cut parts stay in place.</p>
        <p>If a layout check stops, choose <strong>Retry check</strong> or <strong>Undo</strong>.
          You can save a <strong>Project ZIP</strong> to continue later. Wait for a valid layout before cutting.</p>
        <h3>Orders and cutting lists</h3>
        <p>Drop one CSV with your drawings or choose <strong>Import order</strong> in Parts.
          Paste two columns, filename and total quantity, or download the template for the exact part IDs.
          Review each match before pressing <strong>Apply order</strong>.</p>
        <p>Open <strong>Cutting list</strong> after nesting. Select <strong>Show sheet positions</strong>
          to see or print a map for each design. Select a map to see the surrounding pieces.</p>
        <p>Use <strong>Check sheet files</strong> to compare a USB copy with the open job.
          Choose the original sheets ZIP or the folder of DXFs. Even if they match, check any
          drawing warnings and compare holes and outlines with the originals in your cutting software.</p>
        <p>Mark <strong>Already cut</strong> on each finished sheet and save the project.
          In <strong>Revise order</strong>, enter new totals including those already cut.
          Use a version with <strong>Order check</strong> to reopen a linked project.</p>
        <p>Nesting LightBurn projects (.lbrn2 and .lbrn) is a preview feature: check the result in LightBurn before you cut.</p>
        <p>Newer versions are on the <a href="https://github.com/skulitom/Nestbolt/releases">releases page</a>. To report a problem, <a href="https://github.com/skulitom/Nestbolt/issues">open an issue</a> and
          name version {version}.</p>
        <h3>Licences</h3>
        <pre tabIndex={0} {...NAME}>{[files.LICENSE, files['examples/LICENSES.txt'], files['THIRD_PARTY_NOTICES.txt']].join('\n\n')}</pre>
      </dialog>
    </div>
  );
}
