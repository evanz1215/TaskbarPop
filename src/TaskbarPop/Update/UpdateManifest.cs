using System.Buffers.Text;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace TaskbarPop.Update;

/// <summary>發布時和安裝檔放在一起的小檔。簽章對了才能相信裡面的內容。</summary>
internal sealed record UpdateManifest(string Version, long Size, string Sha256, string Signature)
{
    public const int MaxBytes = 64 * 1024;
    public const long MinInstallerSize = 1024 * 1024;
    public const long MaxInstallerSize = 300 * 1024 * 1024;

    /// <summary>程式內嵌的公鑰，PEM 格式。</summary>
    public static string PublicKey
    {
        get
        {
            using var reader = new StreamReader(typeof(UpdateManifest).Assembly.GetManifestResourceStream("update-key.pub")!);
            return reader.ReadToEnd();
        }
    }

    /// <summary>小檔與狀態檔共用：缺欄位、null 與型別不對都丟 JsonException。</summary>
    internal static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        RespectNullableAnnotations = true,
        RespectRequiredConstructorParameters = true,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase, allowIntegerValues: false) },
    };

    /// <summary>格式不對或簽章不符時丟 InvalidDataException。</summary>
    /// <param name="publicKey">PEM 格式的公鑰。</param>
    public static UpdateManifest Read(ReadOnlySpan<byte> content, string publicKey)
    {
        UpdateManifest? manifest;
        try
        {
            manifest = JsonSerializer.Deserialize<UpdateManifest>(content, Json);
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException)
        {
            throw new InvalidDataException("The update manifest is not valid.", ex);
        }
        if (manifest is null || !manifest.IsWellFormed)
            throw new InvalidDataException("The update manifest is not valid.");
        if (!manifest.IsSigned(publicKey))
            throw new InvalidDataException("The signature of the update manifest is not valid.");
        return manifest;
    }

    [JsonIgnore]
    public bool IsWellFormed =>
        UpdateVersion.IsValid(Version)
        && Size is >= MinInstallerSize and <= MaxInstallerSize
        && Sha256.Length == 64 && Sha256.All(char.IsAsciiHexDigitLower)
        && Base64.IsValid(Signature);

    public bool IsSigned(string publicKey)
    {
        if (!IsWellFormed)
            return false;
        using var key = ECDsa.Create();
        key.ImportFromPem(publicKey);
        return key.VerifyData(Encoding.UTF8.GetBytes(SignedText), Convert.FromBase64String(Signature), HashAlgorithmName.SHA256);
    }

    /// <summary>安裝檔的大小與內容都和小檔寫的相同。從頭讀到尾，讀完不關閉。</summary>
    public bool Matches(Stream installer) => installer.Length == Size && Matches(SHA256.HashData(installer));

    public bool Matches(ReadOnlySpan<byte> hash) => Convert.ToHexStringLower(hash) == Sha256;

    // 和 scripts/sign-update.ps1 簽的內容一字不差。
    private string SignedText => $"TaskbarPop-update-v1\n{Version}\n{Size}\n{Sha256}";
}
