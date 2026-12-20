using System.Reflection;

namespace PadPal;

public static class ProductInfo
{
    public static string Name { get; } = typeof(ProductInfo).Assembly.GetCustomAttribute<AssemblyProductAttribute>()!.Product;
}
