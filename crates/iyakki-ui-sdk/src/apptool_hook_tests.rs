//! F-SDK-2480: an app's chat tools are part of the app contract (`UiApp::tool_specs`, `UiApp::run_tool`), so a host can hand them to the core. An app that says
//! nothing offers none and refuses a call in words; an app that declares tools is called by the name it declared.

use crate::app::{Flow, UiApp};
use crate::assistant::ToolSpec;
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::event::UiEvent;

struct Quiet;
impl UiApp for Quiet {
    fn id(&self) -> &'static str {
        "quiet"
    }
    fn title(&self) -> String {
        "Quiet".into()
    }
    fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

struct Counter(u32);
impl UiApp for Counter {
    fn id(&self) -> &'static str {
        "counter"
    }
    fn title(&self) -> String {
        "Counter".into()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("counter_add", "Add one to the counter", "{\"type\":\"object\"}", true)]
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "counter_add" => {
                self.0 += 1;
                Ok(format!("The counter is {}.", self.0))
            }
            other => Err(format!("this app has no tool {other}")),
        }
    }
    fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

#[test]
fn an_app_that_declares_no_tools_offers_none_and_refuses_a_call_in_words() {
    let mut a = Quiet;
    assert!(a.tool_specs().is_empty());
    assert_eq!(a.run_tool("anything", "{}").unwrap_err(), "this app has no tool anything");
}

#[test]
fn an_app_that_declares_tools_is_called_by_the_name_it_declared() {
    let mut a = Counter(0);
    let specs = a.tool_specs();
    assert_eq!((specs[0].name.as_str(), specs[0].ask), ("counter_add", true));
    assert_eq!(a.run_tool("counter_add", "{}").unwrap(), "The counter is 1.");
    assert!(a.run_tool("counter_remove", "{}").is_err());
}
