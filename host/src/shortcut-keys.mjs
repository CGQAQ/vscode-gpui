import { KeybindingParser } from 'vs/base/common/keybindingParser.js';
import { KeyCodeUtils } from 'vs/base/common/keyCodes.js';

// Use the same chord syntax as desktop Code. Physical scan codes require
// keyboard-layout mapping and are intentionally skipped.
export function shortcutKeys(binding) {
  if (typeof binding !== 'string' || !binding.trim()) return;
  const keys = [];
  for (const chord of KeybindingParser.parseKeybinding(binding).chords) {
    if (!chord.keyCode || chord.isModifierKey()) return;
    const key = KeyCodeUtils.toUserSettingsUS(chord.keyCode).toLowerCase();
    keys.push([chord.metaKey && 'cmd', chord.ctrlKey && 'ctrl', chord.altKey && 'alt',
      chord.shiftKey && 'shift', key].filter(Boolean).join('-'));
  }
  return keys.join(' ');
}
