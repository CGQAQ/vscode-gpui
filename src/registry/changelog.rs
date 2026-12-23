//! Resolve release notes only when the user opens the changelog tab.
use super::{Listing, details::Metadata, http};
use anyhow::Result;

pub(crate) fn fetch(item: &Listing) -> Result<Option<String>> {
    fetch_with(item, http::bytes)
}

fn fetch_with(
    item: &Listing,
    mut get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
) -> Result<Option<String>> {
    Metadata::load(item, &mut get)?.markdown("changelog", get)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{METADATA_LIMIT, details::MARKDOWN_LIMIT};
    use serde_json::{Value, json};

    const RELEASE: &str = "https://open-vsx.org/api/Pub/demo/1.0.0";
    const LOG: &str = "https://open-vsx.org/api/Pub/demo/1.0.0/file/CHANGELOG.md";

    fn item() -> Listing {
        Listing {
            id: "Pub.demo".into(),
            display_name: "Demo".into(),
            description: String::new(),
            version: "1.0.0".into(),
            downloads: 0,
            ..Default::default()
        }
    }

    fn metadata() -> Value {
        json!({
            "namespace":"Pub", "name":"demo", "version":"1.0.0",
            "targetPlatform":"darwin-arm64",
            "files": {
                "changelog":LOG,
                "icon":format!("{RELEASE}/file/icon.png"),
                "readme":format!("{RELEASE}/file/README.md"),
            }
        })
    }

    #[test]
    fn reads_only_the_selected_releases_changelog() -> Result<()> {
        for link in [
            LOG.to_owned(),
            LOG.replace("/1.0.0/", "/darwin-arm64/1.0.0/"),
        ] {
            let mut data = metadata();
            data["files"]["changelog"] = json!(link);
            let mut requests = vec![];
            let text = fetch_with(&item(), |url, limit| {
                requests.push((url.to_owned(), limit));
                Ok(Some(if url == RELEASE {
                    serde_json::to_vec(&data)?
                } else {
                    "\u{feff}# 更新 🚀\r\n".as_bytes().to_vec()
                }))
            })?;
            assert_eq!(
                requests,
                [(RELEASE.to_owned(), METADATA_LIMIT), (link, MARKDOWN_LIMIT)]
            );
            assert_eq!(text.as_deref(), Some("# 更新 🚀\r\n"));
        }
        Ok(())
    }

    #[test]
    fn rejects_wrong_id_version_origin_and_encoded_traversal_before_loading_assets() -> Result<()> {
        let load = |data: &Value| {
            fetch_with(&item(), |url, _| {
                assert_eq!(url, RELEASE, "must not fetch a failed validation");
                Ok(Some(serde_json::to_vec(data)?))
            })
        };
        for key in ["version", "namespace", "name", "targetPlatform"] {
            let mut data = metadata();
            data[key] = json!("../other");
            assert!(load(&data).is_err());
        }
        for link in [
            LOG.replace("open-vsx.org", "example.org"),
            LOG.replace("/1.0.0/", "/1.2.0/"),
            LOG.replace("/demo/", "/another/"),
            LOG.replace("/1.0.0/", "/win32-x64/1.0.0/"),
            format!("{LOG}?query"),
            format!("{LOG}#fragment"),
            format!("{LOG}/../../other.md"),
            format!("{LOG}%2f..%2fother.md"),
            format!("{LOG}%5C..%5Cother.md"),
        ] {
            let mut data = metadata();
            data["files"]["changelog"] = json!(link);
            assert!(load(&data).is_err(), "{link}");
        }
        let mut data = metadata();
        data["files"]["changelog"] = Value::Null;
        assert!(load(&data)?.is_none());
        Ok(())
    }

    #[test]
    fn distinguishes_empty_content_from_invalid_or_failed_assets() -> Result<()> {
        let load = |body: Option<Vec<u8>>| {
            let mut body = body;
            fetch_with(&item(), |url, _| {
                if url == RELEASE {
                    return Ok(Some(serde_json::to_vec(&metadata())?));
                }
                assert_eq!(url, LOG);
                Ok(body.take())
            })
        };
        assert!(load(Some(b"  \n".to_vec()))?.is_none());
        for invalid in [
            vec![0xff],
            b"binary\0".to_vec(),
            vec![b'A'; MARKDOWN_LIMIT as usize + 1],
        ] {
            assert!(load(Some(invalid)).is_err());
        }
        assert!(load(None).is_err());
        Ok(())
    }
}
