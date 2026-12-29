import { ValidationStatus } from 'vs/base/common/parsers.js';
import { ProblemMatcherParser, ProblemMatcherRegistry, ProblemPatternParser, ProblemPatternRegistry,
} from 'vs/workbench/contrib/tasks/common/problemMatcher.js';
import { say } from '../words.mjs';

/** What only the log of the tasks says. */
export const note = text => Object.assign(new Error(text.trim()), { quiet: true });

/** What is wrong with a task, for the one who runs it. */
export const taskIssues = Symbol('Load messages');

/** The matchers of a task, as the parser made them. Extensions only see names. */
export const taskMatchers = Symbol('Problem matchers');

/** Who the parsers of Code - OSS tell what is wrong. */
export class Reporter {
  status = new ValidationStatus();
  constructor(tell) {
    this.info = this.warn = text => tell(note(text));
    this.error = this.fatal = text => tell(new Error(text.trim()));
  }
}

// Code - OSS leaves these to extensions, which come later and win.
const usual = {
  problemPatterns: [
    { name: 'tsc', regexp: '^([^\\s].*)[\\(:](\\d+)[,:](\\d+)(?:\\):\\s+|\\s+-\\s+)(error|warning|info)\\s+TS(\\d+)\\s*:\\s*(.*)$',
      file: 1, line: 2, column: 3, severity: 4, code: 5, message: 6 },
    { name: 'gcc', regexp: '^(.+?):(\\d+):(\\d+):\\s*(fatal error|error|warning|note):\\s*(.+)$', file: 1, line: 2, column: 3, severity: 4, message: 5 },
  ],
  problemMatchers: [
    { name: 'tsc', owner: 'typescript', source: 'ts', applyTo: 'closedDocuments', fileLocation: ['relative', '${cwd}'], pattern: '$tsc' },
    { name: 'tsc-watch', base: '$tsc', background: {
      activeOnStart: true,
      beginsPattern: '(?:Starting compilation in watch mode|File change detected\\. Starting incremental compilation)',
      endsPattern: '(?:Found \\d+ errors?|Compilation complete)\\. Watching for file changes\\.',
    } },
    { name: 'gcc', owner: 'cpptools', source: 'gcc', fileLocation: ['autoDetect', '${cwd}'], pattern: '$gcc' },
  ],
};

/** Adds the patterns and matchers of the extensions to the built-in ones. */
export function registerMatchers(extensions, tell, first = [usual]) {
  const reporter = new Reporter(tell);
  const patterns = new ProblemPatternParser(reporter), matchers = new ProblemMatcherParser(reporter);
  const all = [...first, ...extensions.map(extension => extension.contributes)];
  const entries = kind => all.flatMap(item => Array.isArray(item?.[kind]) ? item[kind] : []).filter(entry => typeof entry?.name === 'string' && entry.name);
  for (const entry of entries('problemPatterns')) {
    const pattern = patterns.parse(entry);
    if (pattern) ProblemPatternRegistry.add(entry.name, pattern.patterns ?? pattern);
  }
  for (const entry of entries('problemMatchers')) {
    const matcher = matchers.parse(entry);
    if (matcher) ProblemMatcherRegistry.add(matcher);
  }
}

/** The matchers that somebody can choose for a task. */
export const allMatchers = () => ProblemMatcherRegistry.keys().map(name => ProblemMatcherRegistry.get(name)).filter(matcher => !matcher.deprecated);

/** The matcher that a task of an extension names. */
export function namedMatcher(name) {
  const matcher = ProblemMatcherRegistry.get(name.replace(/^\$/, ''));
  if (!matcher) throw new Error(say`Problem matcher ${name} can't be resolved. The matcher will be ignored`);
  return matcher;
}
