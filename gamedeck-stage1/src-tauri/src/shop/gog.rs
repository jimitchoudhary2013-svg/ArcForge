use super::fetch::LISTS;
use super::{html, Item, Shelf, Shop};
use serde_json::Value;

const PER_PAGE: u32 = 48;

/// Games GOG gives away for good, without copy protection.
pub async fn free(shop: &Shop, page: u32) -> Result<Shelf, String> {
    let url = format!(
        "https://catalog.gog.com/v1/catalog?limit={PER_PAGE}&page={}&order=desc:trending\
         &productType=in:game&price=between:0,0&systems=in:windows",
        page + 1
    );
    let answer = shop.ask("GOG", &url, LISTS).await?;
    let pages = answer.json["pages"].as_u64().unwrap_or(1);
    Ok(Shelf {
        items: read(&answer.json),
        more: u64::from(page) + 1 < pages,
        old: answer.old,
    })
}

fn read(json: &Value) -> Vec<Item> {
    json["products"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|game| {
            let title = html::to_text(game["title"].as_str()?);
            let id = game["id"].as_str()?.to_string();
            let url = game["storeLink"]
                .as_str()
                .filter(|url| super::is_store_page(url))?
                .to_string();
            let cost = game["price"]["finalMoney"]["amount"].as_str()?;
            if title.is_empty() || cost.parse::<f64>().ok()? > 0.0 {
                return None;
            }
            let picture = |key: &str| {
                game[key]
                    .as_str()
                    .filter(|address| {
                        address.starts_with("https://")
                            || (cfg!(debug_assertions) && address.starts_with("data:image/"))
                    })
                    .map(str::to_string)
                    .into_iter()
                    .collect()
            };
            Some(Item {
                store: "gog",
                id,
                wide: picture("coverHorizontal"),
                tall: picture("coverVertical"),
                free: true,
                url,
                title,
                ..Default::default()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_games_that_really_cost_nothing_are_listed() {
        let game = |id: &str, cost: &str, link: &str| {
            json!({ "id": id, "title": "Mystic Land Demo", "storeLink": link,
                "coverHorizontal": "https://images.gog-statics.com/a.png", "coverVertical": "http://plain.example/b.jpg",
                "price": { "final": "$0.00", "finalMoney": { "amount": cost, "currency": "USD" } } })
        };
        let link = "https://www.gog.com/en/game/mystic_land_demo";
        let items = read(&json!({ "pages": 3, "products": [
            game("1718407023", "0.00", link),
            game("2", "4.99", link),
            game("3", "0.00", "https://elsewhere.example/"),
            { "id": "4", "title": "No price", "storeLink": link },
        ] }));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "1718407023");
        assert_eq!(items[0].wide.len(), 1);
        assert!(items[0].tall.is_empty());
    }
}
