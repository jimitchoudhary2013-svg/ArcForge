// Release builds are windowless; debug builds keep a console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    gamedeck_lib::run()
}
