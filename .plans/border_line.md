
border_line is a thing to create borders around things.

  - picture frames, columns, moulded corners.

The pictures here
It's just an extruded profile, etc., with a metallic lighting falloff.
So a shader that is given a profile (round for a pipe, cornice or picture-frame-like),
possibly with a filigree texture that tiles horizontally and repeats along the length of the pipe.

The shader can do other things in the same domain:
sphere + flared bevel, and possibly mitred frame drawing.

Then a simple Rust program using that shader, and a .json format to back the arrangement, lets you play around creating this sort of complex border effect.

wgpu + egui
