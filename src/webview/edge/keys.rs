//! WebView2 tells about a key before its page has it. So the page has to say
//! afterwards whether it used the key.
use super::super::{browser::edge, keys};
use ::windows::Win32::UI::Input::KeyboardAndMouse::*;
use anyhow::Result;
use gpui::{Keystroke, Modifiers};
use serde_json::json;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;

/// The scripts of the page can't see or change what is here.
const WORLD: &str = "code-gpui-keys";
/// Frames of the same site tell it to their page. Others can't, so the
/// workbench has their keys after a moment.
const TELL: &str =
    "(...told) => { try { top.gpuiHeard(...told); } catch { /* Nobody hears it. */ } }";

pub(super) fn attach(view: &ICoreWebView2) -> Result<()> {
    edge::tell(view, "Page.enable", &json!({}))?;
    let script = format!("{}{}", include_str!("keys.js"), keys::watch(TELL));
    let script = json!({"source": script, "worldName": WORLD, "runImmediately": true});
    edge::tell(view, "Page.addScriptToEvaluateOnNewDocument", &script)
}

/// Whether the page used the key that it got just now.
pub(super) async fn uses(view: &ICoreWebView2, code: u32, tab: bool) -> Result<bool> {
    let tree = edge::ask(view, "Page.getFrameTree", json!({})).await?;
    let frame = &tree["frameTree"]["frame"]["id"];
    let world = json!({"frameId": frame, "worldName": WORLD});
    let world = edge::ask(view, "Page.createIsolatedWorld", world).await?;
    let ask = json!({"expression": format!("globalThis.gpuiKey?.({code})"),
        "contextId": world["executionContextId"], "returnByValue": true, "awaitPromise": true});
    let told = edge::ask(view, "Runtime.evaluate", ask).await?;
    let told = &told["result"]["value"];
    Ok(told.is_object() && keys::is_used(told, tab))
}

pub(super) fn held() -> Modifiers {
    // SAFETY: This only reads the state of a key.
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } < 0;
    Modifiers {
        control: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
        platform: down(VK_LWIN) || down(VK_RWIN),
        function: false,
    }
}

/// What a key writes while these are held.
fn written(key: VIRTUAL_KEY, scan: u32, held: Modifiers) -> Option<String> {
    let mut state = [0; 256];
    for (key, is_held) in [
        (VK_CONTROL, held.control),
        (VK_MENU, held.alt),
        (VK_SHIFT, held.shift),
    ] {
        state[usize::from(key.0)] = u8::from(is_held) << 7;
    }
    let mut text = [0; 8];
    // The flag keeps the state of the keyboard as it is.
    // SAFETY: Both buffers are live.
    let length = unsafe { ToUnicode(key.0.into(), scan, Some(&state), &mut text, 4) };
    let text = String::from_utf16(text.get(..length.unsigned_abs() as usize)?).ok()?;
    (!text.is_empty() && !text.starts_with(char::is_control)).then_some(text)
}

fn name(key: VIRTUAL_KEY) -> Option<String> {
    let name = match key {
        VK_SPACE => "space",
        VK_BACK => "backspace",
        VK_RETURN => "enter",
        VK_TAB => "tab",
        VK_UP => "up",
        VK_DOWN => "down",
        VK_RIGHT => "right",
        VK_LEFT => "left",
        VK_HOME => "home",
        VK_END => "end",
        VK_PRIOR => "pageup",
        VK_NEXT => "pagedown",
        VK_BROWSER_BACK => "back",
        VK_BROWSER_FORWARD => "forward",
        VK_ESCAPE => "escape",
        VK_INSERT => "insert",
        VK_DELETE => "delete",
        VK_APPS => "menu",
        VIRTUAL_KEY(code) if (VK_F1.0..=VK_F24.0).contains(&code) => {
            return Some(format!("f{}", code - VK_F1.0 + 1));
        }
        _ => return None,
    };
    Some(name.into())
}

/// The key as GPUI names it. Keys that are only held with others have none.
pub(super) fn stroke(
    key: VIRTUAL_KEY,
    scan: u32,
    mut held: Modifiers,
    tab: bool,
) -> Option<Keystroke> {
    let only_held = matches!(
        key,
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_CAPITAL | VK_PACKET
    ) || (VK_LSHIFT.0..=VK_RMENU.0).contains(&key.0);
    // Alt with these writes a sign by its number.
    let numbers = (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&key.0);
    if only_held || numbers && held == Modifiers::alt() {
        return None;
    }
    let key_char = (held.control && held.alt)
        .then(|| written(key, scan, held))
        .flatten();
    // The zoom of a tab has a key of its own there.
    let size = tab && key == VK_NUMPAD0 && held == Modifiers::control();
    let sign = |held: &mut Modifiers| {
        // GPUI has no Shift for the sign that comes with it.
        let signs = (VK_0.0..=VK_9.0).contains(&key.0)
            || (VK_OEM_1.0..=VK_OEM_3.0).contains(&key.0)
            || (VK_OEM_4.0..=VK_OEM_102.0).contains(&key.0)
            || key == VK_ABNT_C1;
        if held.shift
            && signs
            && let Some(sign) = written(key, scan, Modifiers::shift())
        {
            held.shift = false;
            return Some(sign);
        }
        // SAFETY: This only looks into the layout of the keyboard.
        let sign = unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_CHAR) } & 0xffff;
        let sign = char::from_u32(sign).filter(|sign| *sign != '\0')?;
        Some(sign.to_ascii_lowercase().to_string())
    };
    let key = match size {
        true => "numpad0".into(),
        false => name(key).or_else(|| sign(&mut held))?,
    };
    Some(Keystroke {
        modifiers: held,
        key,
        key_char,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn pressed(key: VIRTUAL_KEY, chord: &'static str) -> (Option<Keystroke>, Keystroke) {
        let expected = Keystroke::parse(chord).unwrap();
        (stroke(key, 0, expected.modifiers, true), expected)
    }

    #[test]
    fn keys_have_the_names_of_gpui() {
        for (key, chord) in [
            (VK_F1, "f1"),
            (VK_F24, "shift-f24"),
            (VK_P, "ctrl-shift-p"),
            (VK_K, "ctrl-k"),
            (VK_TAB, "ctrl-shift-tab"),
            (VK_2, "ctrl-2"),
            (VK_LEFT, "alt-left"),
            (VK_ESCAPE, "escape"),
            (VK_NEXT, "ctrl-pagedown"),
            (VK_NUMPAD0, "ctrl-numpad0"),
            (VK_NUMPAD0, "ctrl-shift-0"),
        ] {
            let (pressed, expected) = pressed(key, chord);
            assert_eq!(pressed, Some(expected), "{chord}");
        }
        assert_eq!(pressed(VK_NUMPAD6, "alt-6").0, None);
        for key in [VK_CONTROL, VK_LMENU, VK_SHIFT, VK_LWIN] {
            assert_eq!(stroke(key, 0, Modifiers::control(), false), None);
        }
        // Which sign it is depends on the layout.
        let shift = Modifiers::control() | Modifiers::shift();
        let sign = stroke(VK_1, 0, shift, false).unwrap();
        assert!(sign.key != "1" && !sign.modifiers.shift, "{sign:?}");
    }
}
