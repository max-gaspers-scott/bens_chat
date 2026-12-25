use crate::get_current_login;
use bens_chat_shared::{
    Chip, Connect4, ImgMessage, SendableContent, TextMessage, TitleMessage, UnsuportedMsg,
};
use image::DynamicImage;
use reqwest::Client;
use termimad::print_text;
use viuer::print;

const BASE_URL: &str = "https://bens-chat.team-stingray.com";

/// CLI-only trait for rendering a message to the terminal.
pub trait Showable {
    async fn show(&self);
}

impl Showable for SendableContent {
    async fn show(&self) {
        match self {
            Self::Text(t) => t.show().await,
            Self::Img(i) => i.show().await,
            Self::Title(t) => t.show().await,
            Self::Con4(b) => b.show().await,
            Self::Unsuportad(u) => u.show().await,
        }
    }
}

impl Showable for TextMessage {
    async fn show(&self) {
        let raw = self.text.to_string();
        let fixed_input = raw.replace("\\n", "\n").replace("\\", "");
        print_text(&fixed_input);
    }
}

impl Showable for TitleMessage {
    async fn show(&self) {
        let raw = self.title.to_string();
        let fixed_input = raw.replace("\\n", "\n").replace("\\", "");
        print!("title: ");
        print_text(&fixed_input);
    }
}

impl Showable for UnsuportedMsg {
    async fn show(&self) {
        let raw = "unsuported".to_string();
        print!("title: ");
        print_text(&raw);
    }
}

impl Showable for ImgMessage {
    async fn show(&self) {
        // `url` holds the object key, e.g. "media/{chat_id}/{uuid}.{ext}".
        match download_img_from_db(&self.url).await {
            Ok(img) => {
                let conf = viuer::Config {
                    absolute_offset: false,
                    ..Default::default()
                };
                println!("img: ");
                if let Err(e) = viuer::print(&img, &conf) {
                    println!("could not print image: {e}");
                }
            }
            Err(e) => println!("could not load image: {e}"),
        }
    }
}

impl Showable for Connect4 {
    async fn show(&self) {
        let name = &self.name;
        let turn = &self.turn;
        match turn {
            Chip::Red => println!("reds turn"),
            Chip::Yellow => println!("yellows turn"),
        }
        println!("{name}");
        let size = 7;
        for r in (0..size).rev() {
            for c in (0..size) {
                let chip = self.grid.get(c).unwrap().row.get(r);
                match chip {
                    Some(c) => match c {
                        Chip::Red => print!("R"),
                        Chip::Yellow => print!("Y"),
                    },
                    None => print!("_"),
                }
                print!(" ");
            }
            println!();
        }
    }
}

/// Fetch an image through the backend's `/media-object` endpoint, which checks
/// chat membership and returns the raw image bytes (no presigned URL involved).
async fn download_img_from_db(object_key: &str) -> Result<DynamicImage, String> {
    let login = get_current_login().ok_or("No current login payload found")?;
    let bytes = Client::new()
        .get(format!("{BASE_URL}/media-object"))
        .query(&[("object_key", object_key)])
        .bearer_auth(&login.token)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    image::load_from_memory(&bytes).map_err(|e| e.to_string())
}
