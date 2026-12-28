use super::fetch::{LISTS, PAGES};
use super::{html, Ask, Item, Need, Page, Price, Screenshot, Shelf, Shop};
use serde_json::Value;

const STORE: &str = "https://store.steampowered.com";
const ART: &str = "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps";
const PER_PAGE: u32 = 50;

/// Steam's own markers for what only adults should be shown.
const ADULTS_ONLY: &[i64] = &[3, 4];

pub fn page_url(app_id: &str) -> String {
    format!("{STORE}/app/{app_id}/")
}

/// Older games have their artwork at a fixed address. For newer ones the
/// window asks for the game's page, which names the right one.
fn wide(app_id: &str) -> Vec<String> {
    vec![format!("{ART}/{app_id}/header.jpg")]
}

fn tall(app_id: &str) -> Vec<String> {
    vec![format!("{ART}/{app_id}/library_600x900.jpg")]
}

pub async fn search(shop: &Shop, ask: &Ask, page: u32) -> Result<Shelf, String> {
    const GAMES: &str = "category1=998";
    let filter = match ask {
        Ask::New => format!("{GAMES}&filter=popularnew&sort_by=Released_DESC"),
        Ask::Free => format!("{GAMES}&maxprice=free"),
        Ask::Demos => "category1=10".to_string(),
        Ask::Tag { id, free } => {
            format!(
                "{GAMES}&tags={id}{}",
                if *free { "&maxprice=free" } else { "" }
            )
        }
        Ask::Search { words } => format!("{GAMES}&term={}", escaped(words)),
        _ => format!("{GAMES}&filter=topsellers"),
    };
    let start = page * PER_PAGE;
    let url = format!(
        "{STORE}/search/results/?query&start={start}&count={PER_PAGE}&{filter}&os=win&l=english&json=1"
    );
    let answer = shop.ask("Steam", &url, LISTS).await?;
    let listed = answer.json["items"].as_array().map_or(0, Vec::len);
    let free = matches!(ask, Ask::Free | Ask::Demos | Ask::Tag { free: true, .. });
    Ok(Shelf {
        items: read_search(&answer.json, free),
        more: listed >= PER_PAGE as usize,
        old: answer.old,
    })
}

/// Each entry is a name and a small picture, whose address holds the id.
fn read_search(json: &Value, free: bool) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for entry in json["items"].as_array().into_iter().flatten() {
        let title = html::to_text(entry["name"].as_str().unwrap_or_default());
        // Bundles and packages have no "/apps/" and nothing to install.
        let Some(id) = entry["logo"].as_str().and_then(app_in) else {
            continue;
        };
        if title.is_empty() || items.iter().any(|item| item.id == id) {
            continue;
        }
        items.push(Item {
            store: "steam",
            wide: wide(&id),
            tall: tall(&id),
            url: page_url(&id),
            free,
            id,
            title,
            ..Default::default()
        });
    }
    items
}

fn app_in(address: &str) -> Option<String> {
    let id: String = address
        .split_once("/apps/")?
        .1
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    is_id(&id).then_some(id)
}

pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 10 && id.chars().all(|ch| ch.is_ascii_digit())
}

pub async fn sale(shop: &Shop) -> Result<Shelf, String> {
    let url = format!("{STORE}/api/featuredcategories/?l=english");
    let answer = shop.ask("Steam", &url, LISTS).await?;
    Ok(Shelf {
        items: read_sale(&answer.json),
        more: false,
        old: answer.old,
    })
}

fn read_sale(json: &Value) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for entry in json["specials"]["items"].as_array().into_iter().flatten() {
        let Some(id) = entry["id"].as_i64().map(|id| id.to_string()) else {
            continue;
        };
        // Type 0 is a game or program; bundles are something else.
        let for_windows = entry["windows_available"].as_bool() != Some(false);
        let title = entry["name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        if entry["type"].as_i64() != Some(0)
            || !for_windows
            || title.is_empty()
            || items.iter().any(|item| item.id == id)
        {
            continue;
        }
        let pictures = ["large_capsule_image", "header_image"]
            .iter()
            .filter_map(|key| https(&entry[*key]))
            .chain(wide(&id))
            .collect();
        items.push(Item {
            store: "steam",
            title,
            wide: pictures,
            tall: tall(&id),
            price: read_price(
                &entry["final_price"],
                &entry["original_price"],
                &entry["discount_percent"],
                &entry["currency"],
            ),
            url: page_url(&id),
            id,
            ..Default::default()
        });
    }
    items
}

fn read_price(now: &Value, was: &Value, off: &Value, currency: &Value) -> Option<Price> {
    let cents = now.as_i64().filter(|cents| *cents > 0)?;
    Some(Price {
        cents,
        was_cents: was.as_i64().unwrap_or(cents),
        percent_off: off.as_i64().unwrap_or(0),
        currency: currency
            .as_str()
            .filter(|code| code.len() == 3)?
            .to_string(),
    })
}

pub async fn page(shop: &Shop, app_id: &str) -> Result<Page, String> {
    if !is_id(app_id) {
        return Err("That isn't a Steam game.".to_string());
    }
    let url = format!("{STORE}/api/appdetails?appids={app_id}&l=english");
    let answer = shop.ask("Steam", &url, PAGES).await?;
    read_page(&answer.json, app_id)
}

fn read_page(json: &Value, app_id: &str) -> Result<Page, String> {
    let entry = &json[app_id];
    // Steam says "fine" with nothing in it for games it does not sell here.
    if entry["success"].as_bool() != Some(true) {
        return Err("Steam has no page for this game in your region.".to_string());
    }
    let data = &entry["data"];
    let adults = data["content_descriptors"]["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .any(|id| ADULTS_ONLY.contains(&id));
    if adults {
        return Err(
            "Steam marks this one as adults only, so ARCFORGE doesn't show it.".to_string(),
        );
    }
    let price = &data["price_overview"];
    Ok(Page {
        id: app_id.to_string(),
        title: text(&data["name"]),
        about: text(&data["short_description"]),
        header: https(&data["header_image"]),
        background: https(&data["background_raw"]).or_else(|| https(&data["background"])),
        screenshots: data["screenshots"]
            .as_array()
            .into_iter()
            .flatten()
            .take(12)
            .filter_map(|shot| {
                Some(Screenshot {
                    small: https(&shot["path_thumbnail"])?,
                    large: https(&shot["path_full"])?,
                })
            })
            .collect(),
        genres: descriptions(&data["genres"]),
        features: descriptions(&data["categories"]),
        developers: strings(&data["developers"]),
        publishers: strings(&data["publishers"]),
        released: Some(text(&data["release_date"]["date"])).filter(|date| !date.is_empty()),
        coming_soon: data["release_date"]["coming_soon"]
            .as_bool()
            .unwrap_or(false),
        free: data["is_free"].as_bool().unwrap_or(false),
        price: read_price(
            &price["final"],
            &price["initial"],
            &price["discount_percent"],
            &price["currency"],
        ),
        runs_on_windows: data["platforms"]["windows"].as_bool().unwrap_or(true),
        // An empty list instead of an object when there are none.
        minimum: needs(&data["pc_requirements"]["minimum"]),
        recommended: needs(&data["pc_requirements"]["recommended"]),
        kind: text(&data["type"]),
        url: page_url(app_id),
    })
}

fn text(value: &Value) -> String {
    html::to_text(value.as_str().unwrap_or_default())
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(text)
        .filter(|text| !text.is_empty())
        .collect()
}

fn descriptions(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| text(&entry["description"]))
        .filter(|text| !text.is_empty())
        .collect()
}

fn https(value: &Value) -> Option<String> {
    let address = value.as_str()?;
    let fine = address.starts_with("https://") || is_sample_picture(address);
    fine.then(|| address.to_string())
}

/// Saved answers for development carry their pictures with them.
fn is_sample_picture(address: &str) -> bool {
    cfg!(debug_assertions) && address.starts_with("data:image/")
}

/// "<li><strong>Memory:</strong> 8 GB RAM<br></li>" and so on.
fn needs(value: &Value) -> Vec<Need> {
    text(value)
        .lines()
        .filter_map(|line| {
            let (what, value) = line.split_once(':')?;
            let (what, value) = (what.trim(), value.trim());
            // Longer than a label is a sentence that happens to have a colon.
            (!value.is_empty() && what.chars().count() <= 24).then(|| Need {
                what: what.trim_end_matches(" *").to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

fn escaped(words: &str) -> String {
    words
        .trim()
        .chars()
        .take(80)
        .collect::<String>()
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Copied from what Steam's own search answered in December 2026.
    #[test]
    fn a_search_answer_becomes_games() {
        let answer = json!({ "desc": "", "items": [
            { "name": "Counter-Strike 2", "logo": "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/730/942c04ef/capsule_sm_120.jpg?t=1793054556" },
            { "name": "Marvel&reg; Rivals", "logo": "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/2767030/642aef5f/capsule_sm_120_alt_assets_11.jpg?t=1798186226" },
            { "name": "A bundle", "logo": "https://shared.fastly.steamstatic.com/store_item_assets/steam/bundles/123/x/capsule.jpg" },
            { "name": "No picture" },
        ] });
        let items = read_search(&answer, true);
        let found: Vec<_> = items
            .iter()
            .map(|i| (i.id.as_str(), i.title.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("730", "Counter-Strike 2"),
                ("2767030", "Marvel\u{ae} Rivals")
            ]
        );
        assert!(items[0].free && items[0].price.is_none());
        assert_eq!(items[0].url, "https://store.steampowered.com/app/730/");
    }

    #[test]
    fn the_sale_keeps_prices_in_the_stores_currency() {
        let answer = json!({ "specials": { "items": [
            { "id": 1091500, "type": 0, "name": "Cyberpunk 2077", "discounted": true, "discount_percent": 70, "original_price": 5999, "final_price": 1799, "currency": "EUR", "windows_available": true, "large_capsule_image": "https://shared.akamai.steamstatic.com/a.jpg", "header_image": "http://not-secure.example/b.jpg" },
            { "id": 5, "type": 1, "name": "A package" },
            { "id": 6, "type": 0, "name": "Only for Mac", "windows_available": false },
        ] } });
        let items = read_sale(&answer);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].price,
            Some(Price {
                cents: 1799,
                was_cents: 5999,
                percent_off: 70,
                currency: "EUR".into()
            })
        );
        assert!(items[0]
            .wide
            .iter()
            .all(|address| address.starts_with("https://")));
    }

    #[test]
    fn a_games_page_is_read_without_its_markup() {
        let answer = json!({ "730": { "success": true, "data": {
            "type": "game", "name": "Counter-Strike 2", "is_free": true,
            "short_description": "Shoot &amp; plant.",
            "header_image": "https://a/header.jpg", "background_raw": "https://a/bg.jpg",
            "platforms": { "windows": true }, "developers": ["Valve"], "publishers": ["Valve"],
            "genres": [{ "id": "1", "description": "Action" }],
            "categories": [{ "id": 1, "description": "Multi-player" }],
            "screenshots": [{ "id": 0, "path_thumbnail": "https://a/s.jpg", "path_full": "https://a/l.jpg" }],
            "release_date": { "coming_soon": false, "date": "21 Aug, 2012" },
            "content_descriptors": { "ids": [2, 5] },
            "pc_requirements": { "minimum": "<strong>Minimum:</strong><br><ul class=\"bb_ul\"><li><strong>OS:</strong> Windows 10<br></li><li><strong>Memory:</strong> 8 GB RAM<br></li><li><strong>Storage:</strong> 85 GB available space</li></ul>" }
        } } });
        let page = read_page(&answer, "730").unwrap();
        assert_eq!(page.about, "Shoot & plant.");
        assert!(page.free && page.price.is_none());
        assert_eq!(page.screenshots.len(), 1);
        let needs: Vec<_> = page
            .minimum
            .iter()
            .map(|n| (n.what.as_str(), n.value.as_str()))
            .collect();
        assert_eq!(
            needs,
            [
                ("OS", "Windows 10"),
                ("Memory", "8 GB RAM"),
                ("Storage", "85 GB available space")
            ]
        );
        assert!(page.recommended.is_empty());
    }

    #[test]
    fn missing_and_adults_only_pages_say_why() {
        assert!(read_page(&json!({ "9": { "success": false } }), "9")
            .unwrap_err()
            .contains("no page"));
        assert!(read_page(&json!({}), "9").is_err());
        let adults = json!({ "9": { "success": true, "data": { "name": "x", "content_descriptors": { "ids": [1, 3] } } } });
        assert!(read_page(&adults, "9").unwrap_err().contains("adults only"));
        // No requirements come as an empty list, not an object.
        let bare =
            json!({ "9": { "success": true, "data": { "name": "x", "pc_requirements": [] } } });
        assert!(read_page(&bare, "9").unwrap().minimum.is_empty());
    }

    #[test]
    fn typed_words_cannot_add_to_the_address() {
        assert_eq!(escaped(" a&maxprice=1#b "), "a%26maxprice%3D1%23b");
        assert_eq!(escaped("Pokémon 2"), "Pok%C3%A9mon%202");
        assert!(!is_id("620/../1") && !is_id("") && is_id("620"));
    }
}
