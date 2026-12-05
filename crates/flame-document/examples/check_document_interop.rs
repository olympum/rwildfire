use rwildfire_flame_document::{FlameDocument, TransformId};
use std::{env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [input, edited, undone] = args.as_slice() else {
        return Err("expected INPUT EDITED UNDONE".into());
    };
    let original = fs::read_to_string(input)?;
    let mut document = FlameDocument::open(&original)?;
    assert!(document.set_translation(TransformId::ordinary(0), 0.125, -0.375)?);
    fs::write(edited, document.save())?;
    assert!(document.undo());
    assert_eq!(document.save(), original);
    fs::write(undone, document.save())?;
    Ok(())
}
