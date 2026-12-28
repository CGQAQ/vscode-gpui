// `extension/context`: what extensions add to the menu of another one, in the
// Extensions view and on its page.

/** The names of VS Code for what a manifest adds. */
const added = {
  extensionHasConfiguration: 'configuration', extensionHasKeybindings: 'keybindings', extensionHasCommands: 'commands',
  extensionHasColorThemes: 'themes', extensionHasFileIconThemes: 'iconThemes', extensionHasProductIconThemes: 'productIconThemes',
};

export function extensionRows(places, extensions) {
  const locationOf = id => extensions.find(e => e.identifier.value.toLowerCase() === id.toLowerCase())?.extensionLocation;
  places.add('extension/context', ({ id, version, link, contributes = [], known }) => id ? {
    values: {
      ...known, extension: id, extensionHasGalleryLink: !!link,
      ...Object.fromEntries(Object.entries(added).map(([name, point]) => [name, contributes.includes(point)])),
    },
    args: [id, { id, version, location: locationOf(id), galleryLink: link }],
  } : undefined).fix([{}]);
}
