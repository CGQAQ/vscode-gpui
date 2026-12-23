// The names of languages as the editor shows them, see `mode_name` in
// src/workbench/picker.rs.
const names = {
  plaintext: 'Plain Text', javascript: 'JavaScript', typescript: 'TypeScript',
  javascriptreact: 'JavaScript React', typescriptreact: 'TypeScript React', cpp: 'C++', shellscript: 'Shell Script',
};
const upper = new Set(['json', 'jsonc', 'css', 'scss', 'html', 'toml', 'yaml', 'sql', 'xml']);

export function languageName(id) {
  if (Object.hasOwn(names, id)) return names[id];
  return upper.has(id) ? id.toUpperCase() : id.charAt(0).toUpperCase() + id.slice(1);
}
