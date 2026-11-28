//! Hardware-independent policy tests; no seat acquisition or modesetting.
use anyhow::Result;
use kerf::{
    bindings::{Action, Binding, Chord},
    state::CompositorState,
};
use smithay::reexports::wayland_server::Display;

#[test]
fn vt_bindings_are_bounded_and_roundtrip() -> Result<()> {
    let config = kerf::config::Config::default();
    let map = config.compiled_bindings()?;
    for vt in 1..=12 {
        assert_eq!(
            map.get(&Chord::parse(&format!("Ctrl+Alt+F{vt}"))?),
            Some(&Action::SwitchVt(vt))
        );
    }
    let encoded = toml::to_string(&config)?;
    let decoded: kerf::config::Config = toml::from_str(&encoded)?;
    assert_eq!(decoded.compiled_bindings()?, map);
    for vt in [0, 13, 255] {
        let mut bindings = kerf::bindings::defaults();
        bindings.push(Binding {
            key: "Super+v".into(),
            action: Action::SwitchVt(vt),
        });
        assert!(kerf::bindings::validate(&bindings).is_err());
    }
    Ok(())
}
#[test]
fn nested_backend_never_queues_vt_actions() -> Result<()> {
    let display = Display::<CompositorState>::new()?;
    let event_loop = calloop::EventLoop::<CompositorState>::try_new()?;
    let mut state = CompositorState::new(display.handle(), event_loop.handle())?;
    state.execute_action(Action::SwitchVt(2));
    assert_eq!(state.pending_vt, None);
    Ok(())
}
#[test]
fn native_vt_request_is_bounded_and_coalesced() -> Result<()> {
    let display = Display::<CompositorState>::new()?;
    let event_loop = calloop::EventLoop::<CompositorState>::try_new()?;
    let mut state = CompositorState::new(display.handle(), event_loop.handle())?;
    state.native_session = true;
    state.execute_action(Action::SwitchVt(2));
    state.execute_action(Action::SwitchVt(4));
    state.execute_action(Action::SwitchVt(0));
    assert_eq!(state.pending_vt.take(), Some(4));
    assert_eq!(state.pending_vt, None);
    Ok(())
}

#[cfg(feature = "udev")]
#[test]
fn native_lock_is_rejected_before_device_acquisition() {
    let config = kerf::config::Config {
        allow_session_lock: true,
        ..Default::default()
    };
    let result = kerf::backend::udev::runtime::run(None, config, None);
    assert!(result.is_err());
    if let Err(error) = result {
        assert!(error.to_string().contains("nested-only"));
    }
}
