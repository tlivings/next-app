fn main() {
    if std::env::var_os("NEXT_RUNE_HELLO").is_some() {
        ios_hello::start();
    } else {
        rune_trial::app().run();
    }
}
