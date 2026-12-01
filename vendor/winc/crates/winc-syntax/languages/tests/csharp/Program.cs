using System;
#region Main
public class Program {
    public static void Main() {
        var path = @"C:\dir\""quoted""";
        Console.WriteLine($"Value {path.Length}");
    }
}
#endregion
