import { KeybindingParser } from 'vs/base/common/keybindingParser.js';
import { KeyCodeUtils, ScanCodeUtils } from 'vs/base/common/keyCodes.js';

// Use the same chord syntax as desktop Code. The window knows the layout of the
// keyboard, so it gets the name of a key by its place as it is.
export function shortcutKeys(binding) {
  if (typeof binding !== 'string' || !binding.trim()) return;
  const keys = [];
  for (const chord of KeybindingParser.parseKeybinding(binding).chords) {
    const { keyCode, scanCode } = chord;
    if (!scanCode && (!keyCode || chord.isModifierKey())) return;
    const key = (scanCode ? `[${ScanCodeUtils.toString(scanCode)}]` : KeyCodeUtils.toUserSettingsUS(keyCode)).toLowerCase();
    keys.push([chord.metaKey && 'cmd', chord.ctrlKey && 'ctrl', chord.altKey && 'alt',
      chord.shiftKey && 'shift', key].filter(Boolean).join('-'));
  }
  return keys.join(' ');
}
