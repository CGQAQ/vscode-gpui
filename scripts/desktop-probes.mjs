// Exact lines from individual native exercises. The common session, trust
// and repository checks run before many exercises and do not identify one.
export const probes = [
  // layout
  ['layout', 'PANEL_POSITION', 'panel_position/probe.rs',
    'Verified panel settings, keyboard moves, resize on all four edges, terminal and Debug Console focus, tasks, reset and session recovery.'],
  ['layout', 'MOVE_VIEWS', 'view_locations/probe.rs',
    'Verified keyboard view placement, webview state, simultaneous trees, built-in Explorer and Search, restart, reset and disposal.'],
  ['layout', 'DETACH', 'detached/probe.rs',
    'Detached editor focus, IME, save, recovery, split edits, return and stale update checks passed', 'stderr'],
  ['layout', 'DETACH_RESTORE', 'detached/probe.rs',
    'Verified separate window restoration, saved size, split focus, dirty text, selection and explicit return across native workbenches.'],
  // editor
  ['editor', 'EDITOR_NAVIGATION', 'smoke/editor_navigation.rs',
    'Verified folded Search Editor navigation, wrapped Unicode diagnostics, Sticky Scroll, minimap markers, keyboard Quick Fix and stale-state rejection after editing.'],
  ['editor', 'STICKY', 'smoke/sticky.rs',
    'Verified Sticky Scroll symbols, wrapped and folded lines, keyboard and mouse navigation, indentation fallback, folding and disable.'],
  ['editor', 'MINIMAP', 'smoke/minimap.rs',
    'Verified minimap pixels, click, drag, toggle, left side, folded and wrapped rows, split independence and unchanged document.'],
  ['editor', 'PROBLEMS', 'smoke/problems.rs',
    'Verified file groups, collapse and expansion, filtered Problems, active-file updates, keyboard and mouse navigation, selection and scrolling across publications, versioned Quick Fixes and provider cleanup.'],
  // explorer
  ['explorer', 'EXPLORER_SELECTION', 'smoke/explorer_selection.rs',
    'Verified Explorer multi-selection, collision review, cancellation, staged copies, moves, dirty editors, batch events and folder drops.'],
  ['explorer', 'EXCLUDES', 'smoke/excludes.rs',
    'Verified per-root Explorer and search exclusions, manual filters, Search Editor handoff, live settings and Quick Open refresh.'],
  ['explorer', 'REPLACEMENT', 'smoke/replacement.rs',
    'Verified search cancellation, read-only replace preview, stale batch rejection, file and match toggles, and selected unsaved replacements.'],
  // git
  ['git', 'GIT_ACTIONS', 'smoke/git_actions.rs',
    'Verified Git review, cancellation, fetch, fast-forward pull, push and stash round trip in the selected worktree.'],
  ['git', 'GIT_PARTIAL', 'smoke/git_partial.rs',
    'Verified diff navigation, hunk and line staging, unstaging, cancelled and confirmed revert, and editor reload.'],
  ['git', 'GIT_MERGE', 'smoke/git_merge.rs',
    'Verified three-way conflict review, acceptance, abort, manual editing and confirmed single-file completion.'],
  ['git', 'GIT_MERGE_DELETE', 'smoke/git_merge.rs',
    'Verified explicit delete approval, keeping the surviving file, independent mode and text choices and unrelated changes.'],
  ['git', 'GIT_RENAME', 'smoke/git_merge.rs',
    'Verified rename groups, dirty editor guards, both cancellation paths, confirmed resolution and preservation of unrelated work.'],
  // debug
  ['debug', 'DEBUG_SOURCE', 'smoke.rs',
    'Verified generated breakpoints via F9, conditions and gutter clicks, a breakpoint pause, session isolation and source tab cleanup.'],
  ['debug', 'DEBUG_TERMINAL', 'smoke/debug_terminal.rs',
    'Verified reviewed DAP terminal declines, cancellation, literal args, working directory, environment, process ID, input, exit and stop.'],
  ['debug', 'TEST_COVERAGE', 'smoke/coverage.rs',
    'Verified per-test and per-task UTF-16 coverage, filter cancellation, hit counts, missed-line navigation, rerun and edit invalidation and profile disposal.'],
  // settings
  ['settings', 'EXTENSION_SETTINGS', 'smoke.rs',
    'Verified contributed settings, lists, objects, exclusion maps, language overrides, validation, inheritance and reset.'],
  ['settings', 'SHORTCUTS', 'menus/user/shortcuts/probe.rs',
    'Verified keyboard capture, conflict review, cancellation, stale write protection, immediate chord dispatch and reset.'],
  // languages
  ['languages', 'TEXTMATE', 'smoke/textmate.rs',
    'Verified quartz syntax colors, injected scope, theme change and removal.'],
  ['languages', 'BUILTIN_INJECTIONS', 'smoke/textmate.rs',
    'Verified javascript syntax colors, injected scope, theme change and removal.'],
  ['languages', 'SYNTAX_TOKENS', 'smoke.rs',
    'Verified extension syntax highlighting, color map and UTF-16 string, comment and regex tokens.'],
  // terminals
  ['terminals', 'EDITOR_TERMINAL', 'terminals/editor/probe.rs',
    'Verified keyboard terminal creation, movement, focus, stable PTY, Code OSS terminal input, host title and disposal.'],
  ['terminals', 'TERMINAL_PROFILES', 'terminals/profiles/probe.rs',
    'Verified user-only private shell profiles, keyboard selection, saved default, working directories, environments and stale launch rejection.'],
  ['terminals', 'TASK_TERMINAL', 'smoke.rs',
    'Verified task PTY, keyboard input, output mirroring, exit code, rerun, restart and cancellation.'],
  ['terminals', 'SHELL', 'smoke.rs',
    'Verified extension shell integration with native PTY, command output, working directory and exit status.'],
  // extensions
  ['extensions', 'WEBVIEW_RESTORE', 'smoke.rs',
    'Verified native webview state, disk recovery, serializer activation and close cleanup.'],
  ['extensions', 'EXTENSION_PROFILES', 'smoke/extension_profiles.rs',
    'Verified profile cancellation, isolated disablement, exact-byte reapproval and switching back to workspace-only extensions.'],
  ['extensions', 'BULK_UPDATES', 'smoke/bulk.rs',
    'Verified Update All Extensions, cancellation before requests and at final review, failed checksum, a shared dependency and a disabled upgrade.'],
  ['extensions', 'OFFLINE_ROLLBACK', 'smoke/offline_rollback.rs',
    'Verified offline extension rollback cancellation, reviewed downgrade and forward restore with no registry requests.'],
  // recovery
  ['recovery', 'HISTORY', 'smoke/history.rs',
    'Verified local history across rename and move, canceled move, edited and deleted file recovery and confirmed history removal.'],
  ['recovery', 'WAIT', 'smoke/wait.rs',
    'Verified --wait file, linked split, goto, diff, window close and failure using private launcher pipes.'],
  ['recovery', 'MERGE_CLI', 'smoke/wait.rs',
    'Verified --merge draft review, completion, cancellation, stale disk protection and binary refusal with --wait.'],
  ['recovery', 'ROUTING', 'routing/probe.rs',
    'Verified independent routed --wait clients, dirty ownership, split tracking, goto, rejection and restricted mode.', 'stderr'],
].map(([area, id, source, marker, stream = 'stdout']) =>
  ({ area, id, source, marker, stream, flag: 'CODE_GPUI_' + id + '_PROBE' }));

export function selection(platform, areas = [], ids = []) {
  for (const area of areas) {
    if (!probes.some(p => p.area === area)) throw new Error('Unknown area ' + area);
  }
  for (const id of ids) {
    if (!probes.some(p => p.id === id)) throw new Error('Unknown probe ' + id);
  }
  if (areas.length && ids.length) throw new Error('Choose --area or --probe.');
  return probes.filter(p => (!areas.length || areas.includes(p.area)) && (!ids.length || ids.includes(p.id)))
    .map(({ id, area, flag, marker, stream }) => {
      const row = { id, area, flag, marker, stream, status: 'pending' };
      if (platform === 'win32') {
        if (id === 'SHELL') row.skip = 'The Bash integration exercise is compiled only on Unix.';
        if (id === 'ROUTING') row.skip = 'Window routing currently requires local Unix domain sockets.';
        if (id === 'TASK_TERMINAL' || id === 'DEBUG_TERMINAL') {
          row.limitation = 'Windows checks terminal state. The separate process existence assertion is Unix-only.';
        }
      }
      if (row.skip) row.status = 'skipped';
      return row;
    });
}
