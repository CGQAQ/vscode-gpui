//! Searches on Open VSX with a category and an order, and lists of IDs.
use super::*;

const PAGE: usize = 25;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Sort {
    #[default]
    Relevance,
    Downloads,
    Rating,
    Date,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub text: String,
    pub category: Option<String>,
    pub sort: Sort,
    /// Look up exactly these. The rest then has no meaning.
    pub ids: Vec<String>,
}

fn url(search: &Search, offset: usize) -> Result<Url> {
    let mut url = search_url(&search.text, offset)?;
    let mut pairs = url.query_pairs_mut();
    if let Some(category) = &search.category {
        pairs.append_pair("category", category);
    }
    let order = match search.sort {
        Sort::Relevance => None,
        Sort::Downloads => Some("downloadCount"),
        Sort::Rating => Some("rating"),
        Sort::Date => Some("timestamp"),
    };
    if let Some(order) = order {
        pairs.append_pair("sortBy", order);
        pairs.append_pair("sortOrder", "desc");
    }
    drop(pairs);
    Ok(url)
}

/// Rows for the IDs that the registry has, and the IDs that it hasn't.
pub struct Found {
    pub page: Page,
    pub missing: Vec<String>,
}

fn lookup(
    ids: &[String],
    offset: usize,
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<Found> {
    for id in ids {
        ensure!(
            split(id).is_some() && id.len() <= 200,
            "Use @id:publisher.name to search by ID."
        );
    }
    let mut items = Vec::new();
    let mut missing = Vec::new();
    for id in ids.iter().skip(offset).take(PAGE) {
        match latest(id, &mut fetch)? {
            Some(item) => items.push(item),
            None => missing.push(id.clone()),
        }
    }
    let end = offset.saturating_add(PAGE);
    ensure!(
        !items.is_empty() || offset > 0 || end < ids.len(),
        "{} is unavailable on Open VSX. The Microsoft Marketplace catalog differs.",
        ids.join(", ")
    );
    let next = (end < ids.len()).then_some(end);
    Ok(Found {
        page: Page { items, next },
        missing,
    })
}

pub fn find(search: &Search, offset: usize) -> Result<Found> {
    let only = |page| Found {
        page,
        missing: Vec::new(),
    };
    if !search.ids.is_empty() {
        return lookup(&search.ids, offset, |url| http::bytes(url, METADATA_LIMIT));
    }
    if search.category.is_none() && search.sort == Sort::Relevance {
        return super::search(&search.text, offset).map(only);
    }
    ensure!(search.text.len() <= 512, "Enter a shorter search term.");
    let data = http::bytes(url(search, offset)?.as_str(), METADATA_LIMIT)?
        .context("Open VSX search is unavailable")?;
    let results = serde_json::from_slice(&data).context("Invalid search response from Open VSX")?;
    Ok(only(page(results, offset)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_and_order_are_parameters_of_the_search() {
        let mut search = Search {
            text: "blue & \"dark\"".into(),
            category: Some("Data Science".into()),
            sort: Sort::Downloads,
            ids: vec![],
        };
        let address = url(&search, 50).unwrap();
        let pairs = address.query_pairs().into_owned().collect::<Vec<_>>();
        let expected = [
            ("query", "blue & \"dark\""),
            ("size", "25"),
            ("offset", "50"),
            ("category", "Data Science"),
            ("sortBy", "downloadCount"),
            ("sortOrder", "desc"),
        ];
        assert_eq!(pairs.len(), expected.len());
        for ((key, value), expected) in pairs.iter().zip(expected) {
            assert_eq!((key.as_str(), value.as_str()), expected);
        }
        search.sort = Sort::Date;
        assert!(
            url(&search, 0)
                .unwrap()
                .as_str()
                .contains("sortBy=timestamp")
        );
        search.sort = Sort::Relevance;
        assert!(!url(&search, 0).unwrap().as_str().contains("sort"));
    }

    #[test]
    fn a_list_of_ids_comes_in_pages_and_names_what_is_missing() {
        let ids = (0..30).map(|i| format!("Pub.ext{i}")).collect::<Vec<_>>();
        let mut asked = 0;
        let mut fetch = |url: &str| {
            asked += 1;
            let name = url.strip_prefix("https://open-vsx.org/api/Pub/").unwrap();
            let name = name.strip_suffix("/latest").unwrap();
            if name == "ext3" {
                return Ok(None);
            }
            Ok(Some(
                format!(r#"{{"namespace":"Pub","name":"{name}","version":"1.0.0"}}"#).into_bytes(),
            ))
        };
        let first = lookup(&ids, 0, &mut fetch).unwrap();
        assert_eq!((first.page.items.len(), first.page.next), (24, Some(25)));
        assert_eq!(first.missing, ["Pub.ext3"]);
        let last = lookup(&ids, 25, &mut fetch).unwrap();
        assert_eq!((last.page.items.len(), last.page.next), (5, None));
        assert!(lookup(&ids[3..4], 0, &mut fetch).is_err());
        assert_eq!(asked, 31);
        // A wrong ID stops the whole list before the first request.
        let wrong = ["Pub.ext1".to_owned(), "../x".to_owned()];
        assert!(lookup(&wrong, 0, |_| panic!("no request")).is_err());
    }
}
