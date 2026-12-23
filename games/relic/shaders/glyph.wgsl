// A carved line that glows and breathes: emission comes from the material, the shader only moves it.
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let k = 0.75 + 0.25 * sin(in.time * 2.4 + in.local_position.x * 3.0 + in.local_position.z * 3.0);
    s.emission = base.emission * k;
    return s;
}
