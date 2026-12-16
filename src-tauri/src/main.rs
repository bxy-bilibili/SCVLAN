#![windows_subsystem = "windows"]

mod proxy;
mod tun_proxy;

use proxy::{ListenerConfig, ListenerInfo, ProxyState};
use tun_proxy::{TunConfig, TunState};
use std::sync::Arc;