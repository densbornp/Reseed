//! Finds the programs installed on a Linux system, backs up the list and installs
//! programs from a backup. Contains no GUI code.

pub mod backup;
pub mod compare;
pub mod config;
pub mod desktop;
pub mod icon;
pub mod install;
pub mod manager;
mod menu;
pub mod model;
pub mod project;
pub mod restore;
pub mod scan;
pub mod shell;
pub mod system;
pub mod update;
