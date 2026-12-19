// The straight edges meet a third-order superellipse with zero curvature.
// Match a radius-r circular fillet at 45 degrees. Limit the reach to half
// a side, progressively reverting to an exact circle for pills and dots.
float corner_reach(float radius, float2 half_size) {
    return min(1.419739 * radius, min(half_size.x, half_size.y));
}

float continuous_quad(float2 corner, float r, float2 half_size) {
    float extent = corner_reach(r, half_size);
    float2 q = corner + extent;
    if (min(q.x, q.y) <= 0.0 || r <= 0.0)
        return max(corner.x, corner.y);
    if (extent <= r)
        return quad_sdf_impl(corner + r, r);

    // Divide by the gradient magnitude so that one unit of distance is one
    // physical pixel even at the diagonal. Reuse GPUI's AA coverage ramp.
    float2 q2 = q * q;
    float norm = pow(abs(dot(q2, q)), 1.0 / 3.0);
    float sd = (norm - extent) * norm * norm * rsqrt(max(dot(q2, q2), 1.0e-12));
    float mix = saturate((extent - r) / (0.419739 * r));
    return lerp(quad_sdf_impl(corner + r, r), sd, mix);
}
