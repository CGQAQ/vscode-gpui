// Loads the bundle of registered.mjs without a browser and writes what VS Code
// registered: browserless.mjs PLATFORM BUNDLE ANSWER
import { writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
const [platform, bundle, answer] = process.argv.slice(2);
let waits = false;
// Anything that is asked of a page: every property is again such a thing.
const stub = (name, settled) => {
  const own = new Map();
  const target = function () {};
  return new Proxy(target, {
    get(t, key) {
      if (key === Symbol.toPrimitive) return hint => hint === 'number' ? 0 : '';
      if (key === Symbol.iterator) return function* () {};
      // What waits for it goes on at once.
      if (key === 'then') return settled || !waits ? undefined : action => { action?.(stub(name, true)); return stub(name); };
      if (key === 'prototype') return t.prototype;
      if (own.has(key)) return own.get(key);
      if (key === 'length') return 0;
      const v = stub(name + '.' + String(key)); own.set(key, v); return v;
    },
    set(t, key, value) { own.set(key, value); return true; },
    has: () => true,
    apply: () => stub(name + '()'),
    construct: () => stub('new ' + name),
    getPrototypeOf: () => Object.prototype,
  });
};
const define = (key, value) => Object.defineProperty(globalThis, key, { value, configurable: true, writable: true });
const product = { version: '1.150.0', quality:'stable', nameShort: 'Code - OSS', nameLong: 'Code - OSS', applicationName: 'code-oss', dataFolderName: '.vscode-oss', urlProtocol: 'code-oss',
  reportIssueUrl:'https://x', licenseUrl:'https://x', defaultChatAgent: { extensionId:'GitHub.copilot', chatExtensionId:'GitHub.copilot-chat', provider: { default:{id:'github',name:'GitHub'}, enterprise:{id:'github-enterprise',name:'GitHub Enterprise'}, google:{id:'google',name:'Google'}, apple:{id:'apple',name:'Apple'} }, providerScopes: [] } };
define('window', globalThis);
define('self', globalThis);
define('document', stub('document'));
define('navigator', { userAgent: 'Mozilla/5.0 Chrome/140 Electron/39 Safari/537', language: 'en', maxTouchPoints: 0, clipboard: stub('clipboard'), keyboard: undefined });
define('location', { href: 'vscode-file://vscode-app/', protocol: 'vscode-file:', host: 'vscode-app', search: '', pathname: '/' , origin:'vscode-file://vscode-app'});
define('vscode', { process: { platform, arch: 'x64', type: 'renderer', versions: { electron: '39', node: '24' }, env: {}, cwd: () => '/', on() {}, }, context: { configuration: () => ({ product }) }, ipcRenderer: stub('ipc'), webFrame: stub('webFrame'), webUtils: stub('webUtils'), ipcMessagePort: stub('port') });
define('matchMedia', () => ({ matches: false, addEventListener() {}, addListener() {}, removeEventListener() {} }));
define('devicePixelRatio', 1);
define('addEventListener', () => {});
define('removeEventListener', () => {});
define('requestAnimationFrame', () => 0);
define('localStorage', { getItem: () => null, setItem() {}, removeItem() {} });
define('sessionStorage', globalThis.localStorage);
for (const name of ['Element','HTMLElement','HTMLDivElement','Node','SVGElement','MouseEvent','KeyboardEvent','UIEvent','DragEvent','CustomElementRegistry','HTMLInputElement','HTMLTextAreaElement','HTMLAnchorElement','HTMLIFrameElement','DocumentFragment','ShadowRoot','CSSStyleSheet','ResizeObserver','MutationObserver','IntersectionObserver','Worker','Image','Range','Selection','DOMRect','ClipboardItem','DataTransfer','PointerEvent','WheelEvent','XMLHttpRequest','FontFace','OffscreenCanvas','DOMParser','Text','Document','Window','HTMLCanvasElement','HTMLImageElement','HTMLButtonElement','HTMLSelectElement','HTMLElementTagNameMap','CSSRule','CSSStyleRule','FocusEvent','InputEvent','CompositionEvent','ClipboardEvent'])
  if (!(name in globalThis)) define(name, class { static [Symbol.hasInstance]() { return false; } });
define('customElements', { define() {}, get() {} });
define('trustedTypes', undefined);
process.on('unhandledRejection', e => console.error('unhandled', e?.message));
define('_VSCODE_FILE_ROOT', 'file:///code/');
define('queryLocalFonts', async () => []);
let all;
define('registered', given => { all = given; });
await import(pathToFileURL(bundle));
const { KeybindingsRegistry, MenuRegistry, MenuId, KeyCodeUtils, ScanCodeUtils, places } = all;

// Some of it is only registered by the parts of the window, which start here
// without anything around them.
const parts = new Set(`PreferencesActionsContribution SettingsEditorTitleContribution OutputContribution UserDataProfilesWorkbenchContribution
  ExtensionsContributions RemoteStatusIndicator UpdateContribution SwitchProductQualityContribution UpdateTitleBarContribution
  UserTasksGlobalActionContribution ShareWorkbenchContribution SyncScroll QuickDiffWorkbenchController NativeLocalizationWorkbenchContribution
  NativeIssueContribution ExternalTerminalContribution WorkspaceSettingsAvailabilityContribution ExtensionDependencyChecker
  AuthenticationContribution`.split(/\s+/));
waits = true;
const services = () => Array.from({ length: 30 }, () => stub('service'));
const start = action => {
  // What fails has registered its entries before.
  try { action(); } catch (error) { if (process.env.CODE_GPUI_SHOW) console.error(error); }
};
const contributions = [...all.contributions.contributionsByPhase.values(), [...all.contributions.contributionsById.values()]].flat();
for (const ctor of new Set(contributions.map(({ ctor }) => ctor))) {
  // The bundle adds a number to a name that several classes have.
  if (parts.has(ctor.name.replace(/\d+$/, ''))) start(() => new ctor(...services()));
  parts.delete(ctor.name.replace(/\d+$/, ''));
}
if (parts.size) throw new Error('Not there: ' + [...parts].join());
start(() => all.registerNotificationCommands(...services()));
start(() => new all.TimelinePaneCommands(...services()));
const views = {
  viewDescriptorService: {
    getViewContainerLocation: container => all.containers.getViewContainerLocation(container),
    getDefaultViewContainerLocation: container => all.containers.getViewContainerLocation(container),
    getViewLocationById: id => all.containers.getViewContainerLocation(all.views.getViewContainer(id)),
    getDefaultContainerById: id => all.views.getViewContainer(id),
  },
};
for (const container of all.containers.all) {
  start(() => all.ViewsService.prototype.registerOpenViewContainerAction.call(views, container));
  for (const view of all.views.getViews(container)) start(() => {
    all.ViewsService.prototype.registerOpenViewAction.call(views, view);
    all.ViewsService.prototype.registerFocusViewAction.call(views, view, container.title);
  });
}

const held = platform === 'darwin' ? 'cmd' : platform === 'win32' ? 'win' : 'meta';
const chord = c => [[c.ctrlKey, 'ctrl'], [c.shiftKey, 'shift'], [c.altKey, 'alt'], [c.metaKey, held]].filter(([on]) => on)
  .map(([, name]) => name + '+').join('') + ('keyCode' in c ? KeyCodeUtils.toUserSettingsUS(c.keyCode) : `[${ScanCodeUtils.toString(c.scanCode)}]`);
const text = value => typeof value === 'string' ? value : value?.value;
// What the menu bar shows, without the marks for Alt.
const inBar = ({ title, command }) => {
  const own = title ?? command?.title, on = command?.toggled;
  return text(on?.mnemonicTitle ?? on?.title ?? own?.mnemonicTitle ?? own)?.replaceAll('&&', '');
};
// The names of a condition, and what it says.
const when = expression => expression?.serialize();
const names = new Map([...MenuId._instances ?? []].map(([name, id]) => [id, name]));
const settings = { ...all.configuration.getConfigurationProperties(), ...all.configuration.getExcludedConfigurationProperties() };
writeFileSync(answer, JSON.stringify({
  settings: Object.entries(settings).filter(([id]) => !id.startsWith('[')).map(([id, { section, source, experiment, agentsWindow, ...item }]) => ({ id, ...item })),
  keys: KeybindingsRegistry.getDefaultKeybindings().map(item => ({
    id: item.command, key: item.keybinding.chords.map(chord).join(' '), args: item.commandArgs, when: when(item.when),
    weight: item.weight1, second: item.weight2, lines: places.keys.get(item),
  })),
  menus: [...names].flatMap(([menu, name]) => MenuRegistry.getMenuItems(menu).filter(item => places.menus.has(item)).map(item => ({
    menu: name, id: item.command?.id, submenu: item.submenu && names.get(item.submenu),
    title: text(item.title ?? item.command?.title), bar: inBar(item), short: text(item.command?.shortTitle), icon: item.command?.icon?.id ?? item.icon?.id,
    group: item.group, order: item.order, when: when(item.when), enabled: when(item.command?.precondition), alt: item.alt?.id,
    toggled: when(item.command?.toggled?.condition ?? item.command?.toggled), hidden: item.isHiddenByDefault,
    args: item.command?.arguments, lines: places.menus.get(item),
  }))),
  names: [...places.names].map(([item, lines]) => ({ ...item, lines })),
  commands: [...MenuRegistry.getCommands()].map(([id, command]) => ({ id, title: text(command.title), category: text(command.category), when: when(command.precondition) })),
}));
process.exit();
