//! The icon of a page, as a PNG file. A blank page in the same place of the
//! browser fetches it, as the page itself can forbid that to its own scripts.
use super::*;

const MOST_BYTES: usize = 256 * 1024;
/// Draws a picture small enough for a tab.
const DRAW: &str = "(async picture => {
    const image = new Image();
    image.src = picture;
    await image.decode();
    const { naturalWidth: width, naturalHeight: height } = image;
    const side = Math.min(64, Math.max(width, height) || 64);
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = side;
    const part = side / (Math.max(width, height) || side);
    const [wide, high] = width && height ? [width * part, height * part] : [side, side];
    canvas.getContext('2d').drawImage(image, (side - wide) / 2, (side - high) / 2, wide, high);
    return canvas.toDataURL('image/png').split(',')[1];
})";

/// The browser finds out the kind of a picture itself, but not of a drawing.
fn as_address(bytes: &[u8], kind: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let begin = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]);
    let begin = begin.trim_start_matches('\u{feff}').trim_start();
    let draws = kind.contains("svg") || begin.starts_with("<svg") || begin.starts_with("<?xml");
    let kind = if draws { "image/svg+xml" } else { "image/png" };
    format!("data:{kind};base64,{}", STANDARD.encode(bytes))
}

/// Read a file from the internet, with the cookies of this place.
async fn load(engine: &Engine, frame: &str, session: &str, url: &str) -> Result<String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let options = json!({"disableCache": false, "includeCredentials": true});
    let wish = json!({"frameId": frame, "url": url, "options": options});
    let found = engine.ask(Some(session), "Network.loadNetworkResource", wish);
    let found = found.await?["resource"].take();
    let status = found["httpStatusCode"].as_f64().unwrap_or_default();
    ensure!(
        found["success"] == true && status < 400.,
        "There is no icon"
    );
    let stream = found["stream"].clone();
    let mut bytes = vec![];
    let whole = loop {
        let wish = json!({"handle": stream, "size": 64 * 1024});
        let part = engine.ask(Some(session), "IO.read", wish).await?;
        let data = part["data"].as_str().unwrap_or_default();
        match part["base64Encoded"] == true {
            true => bytes.extend(STANDARD.decode(data)?),
            false => bytes.extend(data.as_bytes()),
        }
        if part["eof"] == true || bytes.len() > MOST_BYTES {
            break part["eof"] == true;
        }
    };
    engine.call(Some(session), "IO.close", json!({"handle": stream}), None);
    ensure!(whole && !bytes.is_empty(), "The icon is too large");
    let headers = found["headers"].as_object().into_iter().flatten();
    let mut kinds = headers.filter(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    let kind = kinds.next().and_then(|(_, kind)| kind.as_str());
    Ok(as_address(&bytes, kind.unwrap_or_default()))
}

/// The icon as the bytes of a PNG file.
async fn icon(engine: &Engine, context: Option<String>, url: &str) -> Result<Vec<u8>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut wish = json!({"width": 100, "height": 100});
    if let Some(context) = context {
        wish["browserContextId"] = context.into();
    }
    let (target, session) = engine.open(wish).await?;
    let made = async {
        let picture = match url.starts_with("data:") {
            true => url.to_owned(),
            false => load(engine, &target, &session, url).await?,
        };
        let run = json!({"expression": format!("{DRAW}({})", json!(picture)),
            "awaitPromise": true, "returnByValue": true, "timeout": 3000});
        let drawn = engine.ask(Some(&session), "Runtime.evaluate", run).await?;
        let text = drawn["result"]["value"].as_str();
        Ok(STANDARD.decode(text.context("This is no picture")?)?)
    }
    .await;
    engine.close(&target);
    made
}

impl Page {
    pub(super) fn fetch_icon(self: &Rc<Self>, tab: &Tab, url: &str, cx: &mut App) {
        let none = || tab.reporter.tell(|news| news.icon = Some(None));
        let url = match url::Url::parse(url) {
            Ok(url) if matches!(url.scheme(), "http" | "https" | "data") => url.to_string(),
            // The blank page may not read files, but this one can have some.
            Ok(file) if file.scheme() == "file" => {
                let files = tab
                    .files
                    .as_ref()
                    .filter(|files| files.allows(file.as_str()));
                let path = files.and_then(|_| crate::webview::file_path(file.as_str()));
                let size = |path: &PathBuf| path.metadata().map_or(u64::MAX, |facts| facts.len());
                let path = path.filter(|path| size(path) <= MOST_BYTES as u64);
                match path.map(std::fs::read) {
                    Some(Ok(bytes)) => as_address(&bytes, ""),
                    _ => return none(),
                }
            }
            _ => return none(),
        };
        let Some(engine) = self.engine.borrow().clone() else {
            return;
        };
        let (page, context) = (Rc::downgrade(self), self.context());
        let number = tab.load.borrow().number;
        cx.spawn(async move |_| {
            let png = icon(&engine, context, &url).await.ok();
            if let Some(page) = page.upgrade()
                && let Some(tab) = page.tab()
                && tab.load.borrow().number == number
            {
                tab.reporter.tell(|news| news.icon = Some(png));
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn drawings_need_their_kind() {
        let kind = |bytes: &[u8], told: &str| {
            let address = as_address(bytes, told);
            address.split_once(';').unwrap().0.to_owned()
        };
        assert_eq!(
            kind(b"\n<svg xmlns=''/>", "text/plain"),
            "data:image/svg+xml"
        );
        assert_eq!(
            kind(b"<x/>", "image/svg+xml; charset=utf-8"),
            "data:image/svg+xml"
        );
        assert_eq!(kind(b"\x89PNG", "image/png"), "data:image/png");
        assert_eq!(kind(&[0, 0, 1, 0], ""), "data:image/png");
    }
}
