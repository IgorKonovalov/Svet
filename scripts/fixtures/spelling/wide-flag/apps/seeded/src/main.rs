//! Seeded: line 6 is a string literal that is a whole flag spelled British. A sentence
//! string naming the colour and a comment are silent.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let on = args.iter().any(|a| a == "--colour-x");
    println!("colour x is {on}");
}
