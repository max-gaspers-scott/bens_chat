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
        println!("running image interface");
        let path = self.url.clone();
        // from backend:
        // let object_key = format!("media/{}/{}.{}", params.chat_id, Uuid::new_v4(), extension);
        dbg!(&path);
        let url = &format!("{BASE_URL}/media-fetch?object_key={}", path);
        let img = download_img_from_db(url).await;
        let conf = viuer::Config {
            absolute_offset: false,
            ..Default::default()
        };
        println!("img: ");
        viuer::print(&img, &conf).expect("Image printing failed.");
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

#[derive(serde::Deserialize)]
struct Img {
    url: String,
}

async fn download_img_from_db(url: &str) -> DynamicImage {
    let login = get_current_login().expect("No current login payload found");
    let client = Client::new();

    let res = client
        .get(url)
        .bearer_auth(login.token.clone())
        .send()
        .await
        .expect("could not get playload");
    let res: Img = res.json().await.map_err(|e| println!("{e}")).unwrap();

    let presigned_url = res.url;
    // let presigned_url = presigned_url.replace("localhost:9000", "bens-chat.team-stingray.com");

    // let presigned_url = presigned_url.replace("bucket/media", "media-object?object_key=");
    dbg!(&presigned_url);
    let client = reqwest::Client::new();
    let response = client
        .get(&presigned_url)
        .bearer_auth(login.token.clone())
        .send()
        .await
        .unwrap();
    // dbg!(&response);
    let bytes = response.bytes().await.unwrap();
    // dbg!(&bytes);

    image::load_from_memory(&bytes).expect("Failed to load image from memory")
}
