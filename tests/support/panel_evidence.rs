use std::io::{self, Write};

#[derive(Default)]
struct Console(Vec<u8>);

impl Write for Console {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        self.0.extend_from_slice(b"other process\n");
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn offer_and_newline_reach_the_console_in_one_write() {
    let mut console = Console::default();
    let (number, generation, width) = (156, 10, 2560);
    super::emit(
        &mut console,
        format_args!(
            "event=offer output=2 number={number} resource=4 generation={generation} width={width} height=24 bytes={}",
            width * 24 * 4
        ),
    )
    .unwrap();
    assert_eq!(
        console.0,
        b"lom_panel_trial event=offer output=2 number=156 resource=4 generation=10 width=2560 height=24 bytes=245760\nother process\n"
    );
}
