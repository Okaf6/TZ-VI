// Detile one 2D subresource on the card. The address is the same arithmetic
// as tzvi_formats::texture::Layout::offset for a layout without pipe XOR:
// block index from the coordinates, then the x and y pattern tables.

cbuffer Params : register(b0) {
    uint width;
    uint height;
    uint element_bytes;
    uint pitch;
    uint block_w;
    uint block_h;
    uint block_log2;
    uint mip_offset;
    uint tail_x;
    uint tail_y;
    uint is_linear;
    uint z_pattern;
};

ByteAddressBuffer tiled : register(t0);
StructuredBuffer<uint> pattern_x : register(t1);
StructuredBuffer<uint> pattern_y : register(t2);
RWByteAddressBuffer linear_out : register(u0);

uint address_of(uint x, uint y) {
    if (is_linear != 0) {
        return mip_offset + (y * pitch + x) * element_bytes;
    }
    x += tail_x;
    y += tail_y;
    uint row = (y / block_h) * (pitch / block_w);
    uint column = x / block_w;
    return mip_offset
        + ((row + column) << block_log2)
        + (pattern_y[y % block_h] | z_pattern)
        + pattern_x[x % block_w];
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) {
        return;
    }
    uint src = address_of(id.x, id.y);
    uint dst = (id.y * width + id.x) * element_bytes;
    if (element_bytes == 4) {
        linear_out.Store(dst, tiled.Load(src));
        return;
    }
    for (uint i = 0; i < element_bytes; i++) {
        linear_out.Store(dst + i, tiled.Load(src + i) & 0xff);
    }
}
