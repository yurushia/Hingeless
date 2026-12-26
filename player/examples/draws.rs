//! Prints the small draws a game makes in a saved state, as markers for a kit.
//! draws GAME DATA_DIR STATE [KIT]

use player::{Options, Player};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let options = Options { clock: Some(1_766_700_000_000), kit: args.get(4).map(Into::into), ..Options::new(args[1].clone().into(), args[2].clone().into()) };
    let mut player = Player::open(options).expect("the game loads");
    player.load_state(&std::fs::read(&args[3]).unwrap()).expect("the state loads");
    print!("{}", player.draws());
}
