use bens_chat_shared::{Bot, Message};
fn main() {
    let b = Bot::new(String::from("test0"));
    b.no_responce(|msg: Message| {
        println!("{}: {}", msg.sender_name, msg.content);
    });
}
