use macroquad::prelude::*;

fn config() -> Conf {
    Conf {
        window_title: "game-runtime".to_string(),
        window_width: 800,
        window_height: 480,
        high_dpi: false,
        ..Default::default()
    }
}

#[macroquad::main(config)]
async fn main() {
    game_runtime::run().await;
}
