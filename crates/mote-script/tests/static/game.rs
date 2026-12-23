//! Scripts linked into the executable, as on consoles. Built by tests/native.rs, which adds the libraries.

#[path = "../common/mod.rs"]
mod common;

use common::*;
use mote_script::{CSharpHost, StaticBridge};
use std::rc::Rc;

fn main() {
    rewind(&mut start(Rc::new(CSharpHost::new(StaticBridge::start().unwrap()).unwrap()), Some(BAG)));
    println!("static scripts work");
}
