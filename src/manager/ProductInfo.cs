using System.Reflection;

namespace DesktopController;

public static class ProductInfo
{
    public static string Name { get; } = typeof(ProductInfo).Assembly.GetCustomAttribute<AssemblyProductAttribute>()!.Product;
}
