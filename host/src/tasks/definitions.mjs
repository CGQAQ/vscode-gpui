// What extensions say about the kinds of their tasks: which properties belong
// to one and which it needs. Two tasks with the same of them are the same.
import { TaskDefinitionRegistry } from 'vs/workbench/contrib/tasks/common/taskDefinitionRegistry.js';
import { taskMatchers } from './matchers.mjs';

const many = value => Array.isArray(value) ? value : value ? [value] : [];
const empty = { boolean: false, number: 0, integer: 0, string: '' };
const sorted = value => Array.isArray(value) ? value.map(sorted) : value && typeof value === 'object'
  ? Object.fromEntries(Object.keys(value).sort().map(key => [key, sorted(value[key])])) : value;

// What a file says besides the definition. Extensions never see it.
export const configured = Symbol('Configured options');

export function taskDefinitions(extensions, report) {
  const kinds = new Map(), told = new Set();
  function tell(text) {
    if (!told.has(text)) report(text);
    told.add(text);
  }
  function add(list) {
    for (const { identifier, contributes } of list) for (const item of many(contributes?.taskDefinitions)) {
      if (typeof item?.type !== 'string' || !item.type) {
        tell(identifier.value + ': `contributes.taskDefinitions` has an entry without a `type`.');
        continue;
      }
      kinds.set(item.type, item);
      // The parser of tasks.json asks here. Where a kind can run is decided later.
      TaskDefinitionRegistry.taskTypes[item.type] = {
        extensionId: identifier.value, taskType: item.type, required: many(item.required), properties: item.properties ?? {},
      };
    }
  }
  add(extensions);
  return {
    add, kinds, tell,
    /** The definition with what belongs to it, or nothing if something is missing. */
    complete(definition) {
      const { type } = definition, { properties, required } = kinds.get(type) ?? {};
      // Without declared properties, nobody can say what is one.
      if (!properties || !Object.keys(properties).length) return definition;
      const result = { type };
      for (const [key, schema] of Object.entries(properties)) {
        if (definition[key] != null) result[key] = definition[key];
        else if (many(required).includes(key)) {
          const usual = schema?.default ?? empty[schema?.type];
          if (usual === undefined) return tell('A task of the type “' + type + '” is left out, because it has no `' + key + '`: ' + JSON.stringify(definition));
          result[key] = structuredClone(usual);
        }
      }
      return result;
    },
  };
}

/** Whether tasks.json means this task of an extension. */
export function means(own, given, folderOf) {
  const place = folderOf(own);
  return own.definition.type === given.definition.type && (!place || place === (folderOf(given) ?? place)) &&
    JSON.stringify(sorted(own.definition)) === JSON.stringify(sorted(given.definition));
}

/** A task of an extension with what tasks.json says about it. */
export function customize(given, own) {
  const { options, named } = own[configured] ?? {};
  let { execution } = given;
  if (options && execution && !execution.customExecution) {
    const merged = { ...execution.options, ...options };
    if (options.env || execution.options?.env) merged.env = { ...execution.options?.env, ...options.env };
    execution = { ...execution, options: merged };
  }
  const present = own.presentationOptions && { ...given.presentationOptions, ...own.presentationOptions };
  return { ...given, execution, name: named === false ? given.name : own.name, group: own.group ?? given.group,
    isBackground: own.isBackground ?? given.isBackground, presentationOptions: present ?? given.presentationOptions,
    runOptions: { ...given.runOptions, ...own.runOptions }, [taskMatchers]: own[taskMatchers],
    icon: own.icon ?? given.icon, detail: own.detail ?? given.detail, dependencies: own.dependencies, order: own.order, hidden: own.hidden };
}
