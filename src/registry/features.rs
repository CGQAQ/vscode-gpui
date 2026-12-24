//! Read the manifest of a release only when the user opens the features tab.
use super::{Listing, details::Metadata, http};
use crate::installed::features::{Feature, read};
use anyhow::Result;

pub(crate) fn fetch(item: &Listing) -> Result<Vec<Feature>> {
    fetch_with(item, http::bytes)
}

fn fetch_with(
    item: &Listing,
    mut get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<Feature>> {
    let manifest = Metadata::load(item, &mut get)?.manifest(get)?;
    Ok(read(&manifest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const RELEASE: &str = "https://open-vsx.org/api/Pub/demo/1.0.0";

    #[test]
    fn only_the_manifest_of_this_release_counts() {
        let item = Listing {
            id: "Pub.demo".into(),
            version: "1.0.0".into(),
            ..Default::default()
        };
        let look = |link: &str, name: &str| {
            let mut requests = vec![];
            let found = fetch_with(&item, |url, _| {
                requests.push(url.to_owned());
                Ok(Some(serde_json::to_vec(&if url == RELEASE {
                    json!({
                        "namespace":"Pub", "name":"demo", "version":"1.0.0",
                        "files":{"manifest":link, "readme":"https://open-vsx.org/readme"}
                    })
                } else {
                    json!({"publisher":"Pub", "name":name, "activationEvents":["*"]})
                })?))
            });
            (found, requests)
        };
        let link = format!("{RELEASE}/file/package.json");
        let (found, requests) = look(&link, "demo");
        assert_eq!(found.unwrap()[0].rows, [["*"]]);
        assert_eq!(requests, [RELEASE, &link]);
        assert!(look(&link, "other").0.is_err());
        let (found, requests) = look("https://example.org/package.json", "demo");
        assert!(found.is_err() && requests == [RELEASE]);
    }
}
