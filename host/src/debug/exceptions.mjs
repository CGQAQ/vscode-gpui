import { isDeepStrictEqual } from 'node:util';
import { say } from '../words.mjs';

// Filter IDs belong to a debugger type. Its explicit user choices survive
// restarts, but adapter defaults, supported filters and bindings are per session.
export function exceptionFilters(sessions, send) {
  const saved = new Map();
  // Without a program, the filters of the last one are still there to choose from.
  let last;
  const text = value => typeof value === 'string' ? value.trim() || undefined : undefined;

  function save(debugType, filter, enabled, condition, mode) {
    if (!saved.has(debugType)) saved.set(debugType, new Map());
    saved.get(debugType).set(filter, { debugType, filter, enabled, condition, mode });
  }

  function restore(items) {
    if (sessions.size || !Array.isArray(items)) return;
    for (const item of items) {
      if (!text(item?.debugType) || !text(item.filter) || typeof item.enabled !== 'boolean') continue;
      save(item.debugType, item.filter, item.enabled, text(item.condition), text(item.mode));
    }
  }

  function create(session) {
    const { type } = session.dto;
    let descriptors = new Map(), options = false, legacy = false;
    let revision = 0, generation = 0;
    const bindings = new Map();
    const preference = descriptor => saved.get(type)?.get(descriptor.filter) ?? descriptor;
    const supports = descriptor => options && descriptor.supportsCondition;

    const isIdle = () => !sessions.size && last === self;

    function publish() {
      if (isIdle()) bindings.clear();
      else if (!session.focused() || session.stopping) return;
      else if (descriptors.size) last = self;
      const filters = [...descriptors.values()].map(descriptor => {
        const { filter, label, description, conditionDescription } = descriptor;
        const { enabled, condition, mode } = preference(descriptor);
        const result = bindings.get(filter);
        return { filter, label, description, conditionDescription, enabled, condition, mode,
          supportsCondition: supports(descriptor), verified: typeof result?.verified === 'boolean' ? result.verified : undefined,
          message: text(result?.message) };
      });
      (isIdle() ? send : session.publish)({ kind: 'exceptions', session: session.id, revision, filters,
        settings: [...saved.values()].flatMap(items => [...items.values()]) });
    }

    function capabilities(caps) {
      if (session.dto.configuration.noDebug) return false;
      const next = new Map();
      const filters = Array.isArray(caps.exceptionBreakpointFilters) ? caps.exceptionBreakpointFilters : [];
      for (const raw of filters) {
        if (!text(raw?.filter) || next.has(raw.filter)) continue;
        next.set(raw.filter, {
          filter: raw.filter, label: text(raw.label) ?? raw.filter,
          description: text(raw.description), conditionDescription: text(raw.conditionDescription),
          enabled: raw.default === true, supportsCondition: raw.supportsCondition === true,
        });
      }
      const supportsOptions = caps.supportsExceptionFilterOptions === true;
      const needsLegacy = !caps.supportsConfigurationDoneRequest;
      // Some adapters re-announce their capabilities after binding. A
      // duplicate event must not trigger another replacement request.
      if (options === supportsOptions && legacy === needsLegacy &&
          isDeepStrictEqual([...next.values()], [...descriptors.values()])) return false;
      descriptors = next;
      options = supportsOptions;
      legacy = needsLegacy;
      revision++;
      generation++;
      bindings.clear();
      return true;
    }

    async function sync() {
      if (!session.configured) return;
      const request = ++generation;
      const current = () => !session.stopping && generation === request;
      bindings.clear();
      const enabled = [];
      for (const descriptor of descriptors.values()) {
        const { filter, enabled: checked, condition, mode } = preference(descriptor);
        if (!checked) continue;
        // A saved condition may outlive an adapter upgrade or a capability
        // change. Never silently broaden it to an unconditional stop.
        if (condition && !supports(descriptor)) {
          bindings.set(filter, { verified: false, message: 'Condition unsupported by this debugger' });
        } else enabled.push({ filterId: filter, condition, mode });
      }
      publish();
      // Legacy adapters use this request as the end of configuration even
      // with zero filters. Modern ones use configurationDone instead.
      if (!descriptors.size && !legacy) return;
      const args = options ? { filters: [], filterOptions: enabled } : { filters: enabled.map(f => f.filterId) };
      try {
        const response = await session.request('setExceptionBreakpoints', args);
        if (!current() || !Array.isArray(response?.breakpoints)) return;
        enabled.forEach(({ filterId }, i) => {
          const result = response.breakpoints[i];
          bindings.set(filterId, typeof result?.verified === 'boolean' ? result :
            { verified: false, message: 'Adapter returned no exception breakpoint' });
        });
      } catch (error) {
        if (!current()) return;
        for (const { filterId } of enabled) bindings.set(filterId, { verified: false, message: error.message });
        session.publish({ kind: 'output', text: 'Exception breakpoints rejected: ' + error.message });
      }
      publish();
    }

    function breakpoint({ reason, breakpoint }) {
      if (breakpoint?.id == null) return false;
      for (const [filter, previous] of bindings) {
        if (previous.id !== breakpoint.id) continue;
        bindings.set(filter, reason === 'removed'
          ? { verified: false, message: 'Removed by the debug adapter' } : breakpoint);
        publish();
        return true;
      }
      return false;
    }

    const resend = filters => isIdle() ? publish() : Promise.all([...sessions.values()]
      .filter(peer => peer.dto.type === type && filters.some(filter => peer.exceptions.has(filter)))
      .map(peer => peer.exceptions.sync()));
    const live = (id, expected) => (isIdle() || (session.configured && session.focused())) &&
      id === session.id && expected === revision;

    function edit({ session: id, revision: expected, filter, field, value }) {
      const descriptor = descriptors.get(filter);
      if (!descriptor || !live(id, expected)) return;
      const { enabled, condition, mode } = preference(descriptor);
      if (field === 'enabled') save(type, filter, !enabled, condition, mode);
      else if (field === 'condition' && typeof value === 'string' && (!text(value) || supports(descriptor))) {
        save(type, filter, enabled, text(value), mode);
      } else if (field === 'mode' && text(value)) save(type, filter, enabled, condition, value);
      else return;
      return resend([filter]);
    }

    /** One filter changes at once. With more, the user picks the ones that are on. */
    async function choose(request) {
      const all = [...descriptors.values()], expected = revision;
      if (!all.length) return;
      if (all.length === 1) return edit({ session: session.id, revision, filter: all[0].filter, field: 'enabled' });
      const { ok, value } = await request({ type: 'pick', title: 'Exception Breakpoints',
        placeholder: say('Pick enabled exception breakpoints'), canPickMany: true,
        items: all.map((descriptor, handle) => ({ handle, label: descriptor.label, description: descriptor.description,
          picked: preference(descriptor).enabled })) });
      if (!ok || !Array.isArray(value) || !live(session.id, expected)) return;
      const changed = [];
      all.forEach((descriptor, i) => {
        const { enabled, condition, mode } = preference(descriptor);
        if (enabled === value.includes(i)) return;
        save(type, descriptor.filter, !enabled, condition, mode);
        changed.push(descriptor.filter);
      });
      if (changed.length) return resend(changed);
    }

    const self = { capabilities, publish, sync, breakpoint, edit, choose, has: filter => descriptors.has(filter) };
    return self;
  }

  /** The filters of the program with the focus, or of the last one. */
  const current = active => active?.exceptions ?? (sessions.size ? undefined : last);
  return { create, restore, current };
}
