// The Chinese of the app's own sentences, and of the engine's messages that say why a nest failed.
import app from './zh.json';
import engine from './zh-engine.json';

export const chinese: Record<string, string> = { ...app, ...engine };
