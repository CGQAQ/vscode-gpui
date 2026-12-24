// Extensions of a profile as Code OSS writes them: their names, and nothing of
// what they are. An import only names them too. The workbench asks before it
// looks one up, and again before it installs one.
const limit = 1024;
const identifier = value => typeof value === 'string' && value.length <= 256 &&
  /^[a-z0-9][a-z0-9-]*\.[a-z0-9][a-z0-9._-]*$/i.test(value);
const release = value => typeof value === 'string' && /^\d+\.\d+\.\d+[\w.+-]{0,100}$/.test(value);
const plain = value => typeof value === 'string' ? value.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, '').trim().slice(0, 120) : '';

function list(value) {
  if (!Array.isArray(value) || value.length > limit) throw new Error('Invalid extensions of a profile');
  return value;
}

export function decodeExtensions(text) {
  if (typeof text !== 'string') throw new Error('Invalid extensions of a profile');
  const found = new Map();
  for (const item of list(JSON.parse(text))) {
    const id = item?.identifier?.id;
    if (identifier(id)) found.set(id.toLowerCase(), { id, name: plain(item.displayName), disabled: item.disabled === true });
  }
  return [...found.values()];
}

export const encodeExtensions = rows => JSON.stringify(rows.map(({ value }) => value));

const choice = (id, notes, value) => ({ extension: id, value, label: 'Extension ' + id,
  description: notes.filter(Boolean).join(', ') || id });

// What the user can export. The workbench knows the packages of the window.
export function installedRows(installed) {
  return list(installed).filter(own => identifier(own?.id)).map(own => {
    const { id, version, preRelease, disabled, everywhere } = own;
    const name = plain(own.name), pinned = release(version);
    return choice(id, [name, disabled && 'off', pinned ? 'only ' + version : preRelease && 'pre-release',
      everywhere && 'all profiles'], {
      identifier: { id }, displayName: name || id, ...(disabled && { disabled: true }), ...(pinned && { version }),
      ...(!pinned && preRelease && { preRelease: true }), applicationScoped: !!everywhere,
    });
  });
}

// What an import can ask for. An extension that is off in the profile would
// only be downloaded to lie there.
export function missingRows(incoming, installed) {
  const own = new Set(list(installed).map(({ id }) => String(id).toLowerCase()));
  const missing = incoming.filter(({ id }) => !own.has(id.toLowerCase()));
  const wanted = missing.filter(({ disabled }) => !disabled);
  return { rows: wanted.map(({ id, name }) => choice(id, [name], id)), omitted: missing.length - wanted.length };
}
