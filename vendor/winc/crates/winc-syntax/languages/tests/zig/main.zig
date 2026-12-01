const std = @import("std");
pub fn main() void {
    const text =
        \\multi line
        \\string
    ;
    std.debug.print("{s}\n", .{text});
}
