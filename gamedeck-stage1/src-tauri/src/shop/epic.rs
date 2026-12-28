use super::fetch::LISTS;
use super::{html, Item, Shelf, Shop};
use serde_json::Value;

const LIST: &str =
    "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=en-US";
const PAGE: &str = "https://store.epicgames.com";

/// What Epic gives away now, and what comes next.
pub async fn giveaways(shop: &Shop) -> Result<Shelf, String> {
    let answer = shop.ask("Epic", LIST, LISTS).await?;
    Ok(Shelf {
        items: read(&answer.json),
        more: false,
        old: answer.old,
    })
}

fn read(json: &Value) -> Vec<Item> {
    let mut now = Vec::new();
    let mut next = Vec::new();
    let games = json["data"]["Catalog"]["searchStore"]["elements"].as_array();
    for game in games.into_iter().flatten() {
        let title = html::to_text(game["title"].as_str().unwrap_or_default());
        if title.is_empty() {
            continue;
        }
        let promotions = &game["promotions"];
        let running = free_offer(&promotions["promotionalOffers"]);
        let coming = free_offer(&promotions["upcomingPromotionalOffers"]);
        let Some(offer) = running.or(coming) else {
            continue;
        };
        let about = html::to_text(game["description"].as_str().unwrap_or_default());
        let item = Item {
            store: "epic",
            id: game["id"].as_str().unwrap_or(&title).to_string(),
            wide: pictures(
                game,
                &["OfferImageWide", "DieselStoreFrontWide", "featuredMedia"],
            ),
            tall: pictures(
                game,
                &["OfferImageTall", "DieselStoreFrontTall", "Thumbnail"],
            ),
            free: true,
            // Epic repeats the title when there is nothing to say yet.
            about: Some(about).filter(|about| !about.is_empty() && *about != title),
            starts_at: running
                .is_none()
                .then(|| date(offer, "startDate"))
                .flatten(),
            ends_at: date(offer, "endDate"),
            url: page(game),
            title,
            price: None,
        };
        if running.is_some() {
            &mut now
        } else {
            &mut next
        }
        .push(item);
    }
    now.extend(next);
    now
}

/// An offer of 0 percent of the price. Others are ordinary discounts.
fn free_offer(groups: &Value) -> Option<&Value> {
    groups
        .as_array()?
        .iter()
        .flat_map(|group| group["promotionalOffers"].as_array().into_iter().flatten())
        .find(|offer| offer["discountSetting"]["discountPercentage"].as_i64() == Some(0))
}

fn date(offer: &Value, key: &str) -> Option<String> {
    offer[key].as_str().map(str::to_string)
}

fn pictures(game: &Value, kinds: &[&str]) -> Vec<String> {
    let all = game["keyImages"].as_array();
    let mut found = Vec::new();
    for kind in kinds {
        for picture in all.into_iter().flatten().filter(|p| p["type"] == *kind) {
            if let Some(address) = picture["url"].as_str() {
                let fine = address.starts_with("https://")
                    || (cfg!(debug_assertions) && address.starts_with("data:image/"));
                if fine && !found.iter().any(|known| known == address) {
                    found.push(address.replace(' ', "%20"));
                }
            }
        }
    }
    found
}

fn page(game: &Value) -> String {
    let mapped = |key: &Value| key[0]["pageSlug"].as_str().map(str::to_string);
    let slug = mapped(&game["offerMappings"])
        .or_else(|| mapped(&game["catalogNs"]["mappings"]))
        .or_else(|| game["productSlug"].as_str().map(str::to_string))
        .map(|slug| slug.trim_end_matches("/home").to_string())
        .filter(|slug| {
            !slug.is_empty()
                && slug
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '/'))
        });
    match slug {
        Some(slug) => format!("{PAGE}/p/{slug}"),
        // Mystery games have no page of their own yet.
        None => format!("{PAGE}/free-games"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Shortened from Epic's answer on 28 December 2026.
    #[test]
    fn todays_and_the_next_giveaway() {
        let offer = |start: &str, end: &str, share: i64| {
            json!([{ "promotionalOffers": [{ "startDate": start, "endDate": end,
                "discountSetting": { "discountType": "PERCENTAGE", "discountPercentage": share } }] }])
        };
        let answer = json!({ "data": { "Catalog": { "searchStore": { "elements": [
            { "title": "Mystery Game 13", "description": "Mystery Game 13", "productSlug": "[]",
              "keyImages": [], "offerMappings": [], "catalogNs": { "mappings": [] },
              "promotions": { "promotionalOffers": [], "upcomingPromotionalOffers": offer("2026-12-28T16:00:00.000Z", "2026-12-29T16:00:00.000Z", 0) } },
            { "title": "Monument Valley 3", "description": "Monument Valley 3", "productSlug": "monument-valley-3-e8f642",
              "keyImages": [
                { "type": "OfferImageTall", "url": "https://cdn1.epicgames.com/a tall.png" },
                { "type": "OfferImageWide", "url": "https://cdn1.epicgames.com/a.png" },
                { "type": "DieselStoreFrontWide", "url": "https://cdn1.epicgames.com/a.png" } ],
              "offerMappings": [], "catalogNs": { "mappings": [] },
              "promotions": { "promotionalOffers": offer("2026-12-27T16:00:00.000Z", "2026-12-28T16:00:00.000Z", 0), "upcomingPromotionalOffers": [] } },
            { "title": "Only cheaper", "promotions": { "promotionalOffers": offer("a", "b", 50) } },
            { "title": "Nothing on", "promotions": null },
        ] } } } });
        let items = read(&answer);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["Monument Valley 3", "Mystery Game 13"]);
        assert_eq!(
            items[0].url,
            "https://store.epicgames.com/p/monument-valley-3-e8f642"
        );
        assert_eq!(items[0].wide.len(), 1);
        assert_eq!(items[0].tall, ["https://cdn1.epicgames.com/a%20tall.png"]);
        assert_eq!(items[0].starts_at, None);
        assert_eq!(
            items[0].ends_at.as_deref(),
            Some("2026-12-28T16:00:00.000Z")
        );
        assert_eq!(items[1].url, "https://store.epicgames.com/free-games");
        assert_eq!(
            items[1].starts_at.as_deref(),
            Some("2026-12-28T16:00:00.000Z")
        );
    }

    #[test]
    fn an_answer_with_nothing_in_it_is_an_empty_shelf() {
        assert!(read(&json!({ "errors": [] })).is_empty());
    }
}
