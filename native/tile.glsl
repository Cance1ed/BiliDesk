//!PARAM bdcols
//!TYPE float
3.0

//!PARAM bdx
//!TYPE float
1.0

//!PARAM bdy
//!TYPE float
1.0

//!HOOK OUTPUT
//!BIND HOOKED
//!DESC BiliDesk portrait tiles
vec4 hook() {
    vec2 uv = vec2(fract(HOOKED_pos.x * bdcols), HOOKED_pos.y);
    return HOOKED_tex((uv - 0.5) * vec2(bdx, bdy) + 0.5);
}
