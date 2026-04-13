use macroquad::prelude::*;
#[macroquad::main("test")]
async fn main() {
    loop {
        clear_background(DARKBLUE);
        draw_rectangle(100.0, 100.0, 200.0, 200.0, YELLOW);
        draw_text("HELLO WASM", 200.0, 320.0, 40.0, WHITE);
        next_frame().await;
    }
}
