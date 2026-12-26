const DIALOG = 'about';

export function openAbout(event?: Event) {
  event?.preventDefault();
  (document.getElementById(DIALOG) as HTMLDialogElement).showModal();
}

/** A line below the app, and what the site keeps on pages of its own. */
export function About({ version, files }: { version: string; files: Record<string, string> }) {
  return (
    <div class="offline">
      Nestbolt {version}, in one file that needs no network. Nesting LightBurn projects is a preview feature.{' '}
      <a href={`#${DIALOG}`} onClick={openAbout}>About this file</a>
      <dialog id={DIALOG} aria-labelledby="about-title">
        <form method="dialog"><h2 id="about-title">Nestbolt {version}</h2><button>Close</button></form>
        <p>Your drawings stay on this computer: this file sends nothing and loads nothing. The links in it open in a new tab and need a network.</p>
        <p><strong>Save</strong> keeps a project in this browser. Firefox finds it again only while this file keeps its name and its folder, so
          download a <strong>Project ZIP</strong> before you move, rename or replace the file. <strong>Open ZIP</strong> brings the project back in any browser.</p>
        <p>Nesting LightBurn projects (.lbrn2 and .lbrn) is a preview feature: check the result in LightBurn before you cut.</p>
        <p>Newer versions are on the <a href="https://github.com/skulitom/Nestbolt/releases">releases page</a>. To report a problem, <a href="https://github.com/skulitom/Nestbolt/issues">open an issue</a> and
          name version {version}.</p>
        <h3>Licences</h3>
        <pre tabIndex={0}>{[files.LICENSE, files['examples/LICENSES.txt'], files['THIRD_PARTY_NOTICES.txt']].join('\n\n')}</pre>
      </dialog>
    </div>
  );
}
