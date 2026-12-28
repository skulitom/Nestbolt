import { drawings } from './sample.js';
import { grade, type Attempt, type Help, type Session } from './timing.js';

export const questions = {
  difficulty: {
    label: 'Where did you first slow down on the original order?',
    empty: 'Choose a step (optional)',
    choices: ['No difficulty', 'Opening the drawings', 'Importing the order', 'Checking quantities',
      'Setting up the sheet', 'Nesting', 'Downloading the cutting ZIP', 'Checking the ZIP in the trial', 'Other'],
  },
  method: {
    label: 'How were the drawings opened?', empty: 'Unknown',
    choices: ['DXF folder', 'Choose files', 'Drag or paste', 'Couldn’t open them'],
  },
  sorting: {
    label: 'Was the sorting list clear?', empty: 'Not tested',
    choices: ['Clear', 'Some parts were unclear', 'Couldn’t find the list'],
  },
  rotation: {
    label: 'Could you rotate a selected part and undo it?', empty: 'Not tested',
    choices: ['Yes, without help', 'Needed help', 'Couldn’t turn the part'],
  },
};
export const fields = Object.keys(questions) as (keyof typeof questions)[];
export type Answers = Record<keyof typeof questions, string>;
export type Tasks = { first: Attempt; revision?: Attempt };
export type Run = Answers & {
  build: string;
  runId?: string;
  session: Exclude<Session, ''>;
  help: Exclude<Help, ''>;
  notes: string;
  tasks: Tasks;
};

// A fresh random value per trial, never stored in the browser. Two saves of
// one form can be recognised even when the note or the filename changes.
export function newRunId() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, '0')).join('');
}

export function trialReport(run: Run) {
  return {
    format: 'nestbolt-workshop-1', ...run, decision: grade(run.tasks.first, run.session, run.help),
    target: 'First cutting ZIP correct under 300000 ms, first attempt without help',
    elapsedSource: 'Original local file time minus task start. Null means timing unavailable.',
    sample: drawings.map(({ name, first, revision }) => ({ name, first, revision })),
  };
}
