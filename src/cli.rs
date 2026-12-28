// SPDX-FileCopyrightText: 2026 Eric Tian <thxdaemon@gmail.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Command line parsing.
//!
//! Every invocation names an action: `run` creates the sandbox if it is not
//! running and runs a command in it, `attach` joins a running one, `stop`,
//! `status` and `list` inspect or retire it.
//!
//! Options may appear before or after the name. Everything from the first word
//! of the command onwards is passed on verbatim, so it never has to be escaped;
//! a command whose first word starts with `-` needs `--`:
//!
//!     sbox run demo -- sh -c 'echo hi'

use crate::config::PkiMode;
use crate::name::Name;
use clap::{Args, Parser, Subcommand};
use toml::{Table, Value};

#[derive(Parser, Debug)]
#[command(
    name = "sbox",
    version = crate::config::VERSION,
    about = "Unprivileged sandbox bootstrapper with persistent namespaces

Copyright © 2026 Eric Tian <thxdaemon@gmail.com>.
All rights reserved.

This program is free software: you can redistribute it and/or modify it under 
the terms of the GNU Affero General Public License as published by the 
Free Software Foundation, either version 3 of the License, or (at your option) 
any later version.
This program is distributed in the hope that it will be useful, but 
WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or 
FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General Public License 
for more details.
You should have received a copy of the GNU Affero General Public License along 
with this program. If not, see <https://www.gnu.org/licenses/>.",
    after_help = "CONFIG FILES:
    $XDG_CONFIG_HOME/sbox/config.toml            program settings
    $XDG_CONFIG_HOME/sbox/global.toml            defaults for every sandbox
    $XDG_CONFIG_HOME/sbox/sandbox.d/<name>.toml  specified sandbox's settings
    
See sbox(1) for details.",
    disable_help_subcommand = true,
    arg_required_else_help = true
)]
pub(crate) struct Cli {
    /// Print the resolved settings and extra diagnostics
    #[arg(short, long, global = true)]
    pub verbose: bool,
    #[command(subcommand)]
    action: Cmd,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Cmd {
    /// Create the sandbox if needed, then run a command in it
    Run(RunArgs),
    /// Run a command in a sandbox that is already running
    Attach(AttachArgs),
    /// Stop a sandbox
    Stop {
        /// Sandbox name
        #[arg(value_name = "NAME", value_parser = parse_name)]
        name: Name,
    },
    /// Show the state of a sandbox
    Status {
        /// Sandbox name
        #[arg(value_name = "NAME", value_parser = parse_name)]
        name: Name,

        /// Print the state as JSON
        #[arg(short = 'j', long)]
        json: bool,
    },
    /// List the running sandboxes
    List,
}

#[derive(Args, Debug)]
pub(crate) struct RunArgs {
    /// Sandbox name
    #[arg(value_name = "NAME", value_parser = parse_name)]
    pub name: Name,

    /// Use DIR as the in-sandbox $HOME (default: <sandbox_root>/<name>)
    #[arg(long, value_name = "DIR", help_heading = "Sandbox")]
    pub sandbox_dir: Option<String>,

    /// Skip copying the home skeleton (default: /etc/skel) into a new sandbox home
    #[arg(long, help_heading = "Sandbox")]
    pub no_home_skeleton: bool,

    /// Hostname inside the sandbox
    #[arg(long, value_name = "NAME", help_heading = "Sandbox")]
    pub hostname: Option<String>,

    /// Keep the host hostname
    #[arg(
        short = 'H',
        long,
        help_heading = "Sandbox",
        conflicts_with = "hostname"
    )]
    pub real_hostname: bool,

    /// Map uid/gid 0 into the sandbox
    #[arg(long, help_heading = "Sandbox")]
    pub fakeroot: bool,

    /// Allow nested user namespaces inside
    #[arg(short = 'N', long, help_heading = "Sandbox")]
    pub nested: bool,

    /// Start the sandbox without attaching; implies --keep
    #[arg(long, help_heading = "Sandbox")]
    pub no_attach: bool,

    /// Keep the sandbox running after its last session ends
    #[arg(short = 'k', long, help_heading = "Sandbox")]
    pub keep: bool,

    /// Share DIR read-write
    #[arg(
        short = 's',
        long = "share",
        value_name = "DIR",
        help_heading = "Sharing"
    )]
    pub share: Vec<String>,

    /// Share DIR read-only
    #[arg(long = "ro-share", value_name = "DIR", help_heading = "Sharing")]
    pub ro_share: Vec<String>,

    /// Do not bind the real /etc/resolv.conf
    #[arg(long, help_heading = "Sharing")]
    pub no_bind_resolv_conf: bool,

    /// Do not share X11 sockets and credentials
    #[arg(short = 'x', long = "no-x11", help_heading = "Sharing")]
    pub no_x11: bool,

    /// Do not share DRI nodes
    #[arg(long = "no-dri", help_heading = "Sharing")]
    pub no_dri: bool,

    /// Do not share PipeWire/PulseAudio sockets
    #[arg(long = "no-audio", help_heading = "Sharing")]
    pub no_audio: bool,

    /// Do not share Wayland sockets
    #[arg(long = "no-wayland", help_heading = "Sharing")]
    pub no_wayland: bool,

    /// How to share ~/.pki
    #[arg(long, value_name = "MODE", value_enum, help_heading = "Sharing")]
    pub pki: Option<PkiMode>,

    /// Share the real dbus sockets instead of filtered proxies (dangerous)
    #[arg(short = 'D', long = "share-raw-dbus", help_heading = "D-Bus")]
    pub share_raw_dbus: bool,

    /// xdg-dbus-proxy rule for the session bus, as KIND=RULE
    #[arg(
        short = 'd',
        long = "dbus-session-rule",
        value_name = "KIND=RULE",
        help_heading = "D-Bus"
    )]
    pub dbus_session_rule: Vec<String>,

    /// xdg-dbus-proxy rule for the system bus, as KIND=RULE
    #[arg(
        long = "dbus-system-rule",
        value_name = "KIND=RULE",
        help_heading = "D-Bus"
    )]
    pub dbus_system_rule: Vec<String>,

    /// Do not add the built-in dbus proxy rules
    #[arg(long, help_heading = "D-Bus")]
    pub no_default_dbus_rules: bool,

    /// Show dbus proxy logs
    #[arg(long, help_heading = "D-Bus")]
    pub debug_dbus: bool,

    /// Disable all GUI workarounds
    #[arg(long, help_heading = "GUI")]
    pub no_gui_workarounds: bool,

    /// Do not share user GTK configs
    #[arg(long, help_heading = "GUI")]
    pub no_gtk_config: bool,

    /// Do not share user icons
    #[arg(long, help_heading = "GUI")]
    pub no_icons: bool,

    /// Do not share user fonts
    #[arg(long, help_heading = "GUI")]
    pub no_fonts: bool,

    /// Do not share user fontconfig configs
    #[arg(long, help_heading = "GUI")]
    pub no_fontconfig: bool,

    /// Do not set IBUS_USE_PORTAL=1
    #[arg(long, help_heading = "GUI")]
    pub no_ibus: bool,

    /// Command to run inside the sandbox; everything after NAME, so a
    /// command that starts with "-" follows a "--"
    #[arg(
        value_name = "COMMAND",
        trailing_var_arg = true,
        num_args = 0..,
        help_heading = "Command"
    )]
    command: Vec<String>,
}

#[derive(Args, Debug)]
pub(crate) struct AttachArgs {
    /// Sandbox name
    #[arg(value_name = "NAME", value_parser = parse_name)]
    pub name: Name,

    /// Command to run inside the sandbox; everything after NAME, so a
    /// command that starts with "-" follows a "--"
    #[arg(
        value_name = "COMMAND",
        trailing_var_arg = true,
        num_args = 0..,
        help_heading = "Command"
    )]
    command: Vec<String>,
}

impl Cli {
    /// Parse the process arguments. Help, version and usage errors exit here,
    /// the way every clap-based command does.
    pub fn parse() -> Cli {
        <Cli as clap::Parser>::parse()
    }

    /// The action this invocation names, for the module that builds it.
    pub fn action(&self) -> &Cmd {
        &self.action
    }
}

impl RunArgs {
    /// This invocation's sandbox settings as the last configuration layer.
    /// Only the keys it actually sets appear, so every other setting keeps the
    /// value the files gave it.
    pub fn sandbox_layer(&self) -> Value {
        let mut layer = Table::new();

        if let Some(dir) = &self.sandbox_dir {
            layer.insert("dir".into(), dir.as_str().into());
        }
        if self.no_home_skeleton {
            layer.insert("home_skeleton".into(), false.into());
        }

        if self.real_hostname {
            layer.insert("hostname".into(), true.into());
        } else if let Some(hostname) = &self.hostname {
            layer.insert("hostname".into(), hostname.as_str().into());
        }

        if self.fakeroot {
            layer.insert("fakeroot".into(), true.into());
        }
        if self.nested {
            layer.insert("nested".into(), true.into());
        }

        let mut shares = Table::new();
        if self.no_x11 {
            shares.insert("x11".into(), false.into());
        }
        if self.no_wayland {
            shares.insert("wayland".into(), false.into());
        }
        if self.no_dri {
            shares.insert("dri".into(), false.into());
        }
        if self.no_audio {
            shares.insert("audio".into(), false.into());
        }
        if self.no_bind_resolv_conf {
            shares.insert("resolv_conf".into(), false.into());
        }
        if let Some(pki) = self.pki {
            shares.insert("pki".into(), pki.as_str().into());
        }
        if !shares.is_empty() {
            layer.insert("shares".into(), Value::Table(shares));
        }

        let gui_off = self.no_gui_workarounds;
        let mut gui = Table::new();
        if gui_off || self.no_gtk_config {
            gui.insert("gtk_config".into(), false.into());
        }
        if gui_off || self.no_icons {
            gui.insert("icons".into(), false.into());
        }
        if gui_off || self.no_fonts {
            gui.insert("fonts".into(), false.into());
        }
        if gui_off || self.no_fontconfig {
            gui.insert("fontconfig".into(), false.into());
        }
        if gui_off || self.no_ibus {
            gui.insert("ibus".into(), false.into());
        }
        if !gui.is_empty() {
            layer.insert("gui".into(), Value::Table(gui));
        }

        let mut dbus = Table::new();
        if self.share_raw_dbus {
            dbus.insert("raw".into(), true.into());
        }
        if self.debug_dbus {
            dbus.insert("debug".into(), true.into());
        }
        if self.no_default_dbus_rules {
            dbus.insert("no_default_rules".into(), true.into());
        }
        if !self.dbus_session_rule.is_empty() {
            dbus.insert("session".into(), self.dbus_session_rule.clone().into());
        }
        if !self.dbus_system_rule.is_empty() {
            dbus.insert("system".into(), self.dbus_system_rule.clone().into());
        }
        if !dbus.is_empty() {
            layer.insert("dbus".into(), Value::Table(dbus));
        }

        let mut binds = Vec::new();
        for source in &self.share {
            binds.push(bind(source, "rw"));
        }
        for source in &self.ro_share {
            binds.push(bind(source, "ro"));
        }
        if !binds.is_empty() {
            layer.insert("bind".into(), binds.into());
        }

        if !self.command.is_empty() {
            layer.insert("command".into(), self.command.to_vec().into());
        }

        Value::Table(layer)
    }
}

impl AttachArgs {
    /// The command this invocation names as the last configuration layer.
    /// Only `command` appears, so the files keep every other setting.
    pub fn command_layer(&self) -> Value {
        let mut layer = Table::new();

        if !self.command.is_empty() {
            layer.insert("command".into(), self.command.to_vec().into());
        }

        Value::Table(layer)
    }
}

/// One [[bind]] entry: the source and the mode. The destination defaults to the
/// source, so the layer leaves it out.
fn bind(source: &str, mode: &str) -> Value {
    let mut table = Table::new();
    table.insert("source".into(), source.into());
    table.insert("mode".into(), mode.into());
    Value::Table(table)
}

fn parse_name(name: &str) -> Result<Name, String> {
    Name::parse(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("sbox").chain(args.iter().copied())).expect("parse")
    }

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("sbox").chain(args.iter().copied()))
    }

    /// The name the command line gave, whichever command it is.
    fn named(cli: &Cli) -> &Name {
        match &cli.action {
            Cmd::Run(args) => &args.name,
            Cmd::Attach(args) => &args.name,
            Cmd::Stop { name } | Cmd::Status { name, .. } => name,
            Cmd::List => panic!("list names no sandbox"),
        }
    }

    /// The command the command line gave, whichever command it is.
    fn command(cli: &Cli) -> Option<Vec<String>> {
        let argv = match &cli.action {
            Cmd::Run(args) => args.command.clone(),
            Cmd::Attach(args) => args.command.clone(),
            Cmd::Stop { .. } | Cmd::Status { .. } | Cmd::List => return None,
        };
        Some(argv).filter(|argv| !argv.is_empty())
    }

    #[test]
    fn run_takes_the_command_verbatim() {
        let cli = cli(&["run", "demo", "sh", "-c", "echo hi"]);
        assert_eq!(named(&cli).as_str(), "demo");
        assert_eq!(command(&cli).unwrap(), ["sh", "-c", "echo hi"]);
    }

    #[test]
    fn double_dash_is_dropped() {
        assert_eq!(
            command(&cli(&["run", "demo", "--", "sh", "-c", "echo hi"])).unwrap(),
            ["sh", "-c", "echo hi"]
        );
        assert!(command(&cli(&["run", "demo"])).is_none());
    }

    #[test]
    fn options_come_before_the_command() {
        let cli = cli(&["run", "-x", "-s", "/data", "--ro-share", "/srv", "demo"]);
        assert_eq!(named(&cli).as_str(), "demo");
        assert!(command(&cli).is_none());
    }

    #[test]
    fn a_command_may_start_with_a_dash_after_the_separator() {
        assert_eq!(command(&cli(&["run", "demo", "--", "-x"])).unwrap(), ["-x"]);
    }

    #[test]
    fn attach_takes_only_the_command() {
        let cli = cli(&["attach", "demo", "--", "sh", "-c", "echo hi"]);
        assert_eq!(named(&cli).as_str(), "demo");
        assert_eq!(command(&cli).unwrap(), ["sh", "-c", "echo hi"]);
    }

    #[test]
    fn subcommands() {
        assert!(matches!(cli(&["list"]).action(), Cmd::List));
        match cli(&["stop", "demo"]).action() {
            Cmd::Stop { name } => assert_eq!(name.as_str(), "demo"),
            other => panic!("{other:?}"),
        }
        match cli(&["status", "demo"]).action() {
            Cmd::Status { name, json } => {
                assert_eq!(name.as_str(), "demo");
                assert!(!*json);
            }
            other => panic!("{other:?}"),
        }
        match cli(&["status", "-j", "demo"]).action() {
            Cmd::Status { json, .. } => assert!(*json),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_subcommand_is_required() {
        assert!(parse(&[]).is_err());
        assert!(parse(&["demo"]).is_err());
        assert!(parse(&["run"]).is_err());
    }

    #[test]
    fn invalid_names_are_rejected() {
        assert!(parse(&["run", "bad/name"]).is_err());
        assert!(parse(&["stop", "bad name"]).is_err());
        assert!(parse(&["status", "bad/name"]).is_err());
    }

    #[test]
    fn pki_modes_are_validated() {
        assert!(parse(&["run", "--pki", "isolate", "demo"]).is_ok());
        assert!(parse(&["run", "--pki", "sometimes", "demo"]).is_err());
    }

    #[test]
    fn verbose_is_global() {
        assert!(cli(&["-v", "run", "demo"]).verbose);
        assert!(cli(&["run", "-v", "demo"]).verbose);
        assert!(cli(&["run", "demo", "--verbose"]).verbose);
    }

    #[test]
    fn keep_and_no_attach() {
        match cli(&["run", "-k", "--no-attach", "demo"]).action() {
            Cmd::Run(args) => {
                assert!(args.keep);
                assert!(args.no_attach);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn hostname_switches_conflict() {
        assert!(parse(&["run", "-H", "--hostname", "x", "demo"]).is_err());
    }
}

#[cfg(test)]
mod layer_tests {
    use super::{Cli, Cmd};
    use crate::config::{BindMode, Config, Hostname};
    use clap::Parser;

    fn applied(tag: &str, args: &[&str]) -> Config {
        let base = std::env::temp_dir().join(format!("sbox-apply-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cli = Cli::try_parse_from(std::iter::once("sbox").chain(args.iter().copied()))
            .expect("parse");
        let layer = match cli.action() {
            Cmd::Run(args) => args.sandbox_layer(),
            Cmd::Attach(args) => args.command_layer(),
            other => panic!("the test command names a sandbox: {other:?}"),
        };
        let mut config = Config::under_with(&base, layer);
        config.base.verbose = cli.verbose;
        if let Cmd::Run(args) = cli.action() {
            config.keep = args.keep;
            config.no_attach = args.no_attach;
        }
        config
    }

    #[test]
    fn gui_switches() {
        let config = applied("gui-all", &["run", "--no-gui-workarounds", "demo"]);
        assert!(!config.sandbox.gui.gtk_config);
        assert!(!config.sandbox.gui.icons);
        assert!(!config.sandbox.gui.fonts);
        assert!(!config.sandbox.gui.fontconfig);
        assert!(!config.sandbox.gui.ibus);

        let config = applied("gui-icons", &["run", "--no-icons", "demo"]);
        assert!(!config.sandbox.gui.icons);
        assert!(config.sandbox.gui.fonts);
    }

    #[test]
    fn dbus_flags() {
        let config = applied(
            "dbus",
            &[
                "run",
                "--share-raw-dbus",
                "--debug-dbus",
                "--dbus-system-rule",
                "own=org.example",
                "demo",
            ],
        );
        assert!(config.sandbox.dbus.raw);
        assert!(config.sandbox.dbus.debug);
        assert!(
            config
                .sandbox
                .dbus
                .system
                .contains(&"own=org.example".to_string())
        );
    }

    #[test]
    fn run_flags() {
        let config = applied(
            "run",
            &["run", "-k", "--no-attach", "-N", "--fakeroot", "demo"],
        );
        assert!(config.persistent());
        assert!(config.no_attach());
        assert!(config.sandbox.nested);
        assert!(config.sandbox.fakeroot);
    }

    #[test]
    fn attach_carries_only_its_command() {
        let config = applied("attach", &["attach", "demo", "--", "sh", "-c", "echo hi"]);
        assert!(config.sandbox.shares.x11);
        assert!(!config.verbose());
        assert!(!config.persistent());
        assert_eq!(config.sandbox.command, ["sh", "-c", "echo hi"]);
    }

    #[test]
    fn hostname_flags() {
        let real = applied("hostname-real", &["run", "-H", "demo"]);
        assert_eq!(real.sandbox.hostname, Hostname::Real);

        let named = applied("hostname-named", &["run", "--hostname", "x", "demo"]);
        assert_eq!(named.sandbox.hostname, Hostname::Named("x".into()));
    }

    #[test]
    fn shares_become_binds() {
        let config = applied(
            "shares",
            &["run", "-s", "/data", "--ro-share", "/srv", "demo"],
        );
        assert_eq!(config.sandbox.binds.len(), 2);
        assert_eq!(config.sandbox.binds[0].source, "/data");
        assert_eq!(config.sandbox.binds[0].dest, None);
        assert_eq!(config.sandbox.binds[0].mode, BindMode::Rw);
        assert_eq!(config.sandbox.binds[1].mode, BindMode::Ro);
    }

    #[test]
    fn verbose_is_global() {
        for args in [
            &["-v", "run", "demo"][..],
            &["run", "-v", "demo"],
            &["run", "demo", "--verbose"],
        ] {
            assert!(applied("verbose", args).verbose());
        }
    }
}
