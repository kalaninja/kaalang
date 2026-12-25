use super::{Node, Pen, block, write_shape, write_start_label};

pub(super) fn name(label: &str) -> String {
    format!("Action: {label}")
}

pub(super) fn write(svg: &mut String, pen: &Pen, node: &Node) {
    let shape = block(node, pen.look.style.block_corner);
    write_shape(svg, pen, &shape, &[]);
    write_start_label(svg, node);
}
