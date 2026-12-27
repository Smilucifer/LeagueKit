<#
.SYNOPSIS
  Download and SHA-256 verify official Apache-2.0 PaddleOCR v5 + v4 ONNX models
  and dictionaries into src-tauri/resources/models/ for bundled Tauri releases.
#>
param(
    [string]$TargetDir = (Join-Path (Split-Path $PSScriptRoot -Parent) "src-tauri\resources\models")
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null

$assets = @(
    @{
        Name   = "ch_PP-OCRv5_rec_mobile.onnx"
        Sha256 = @(
            "5825fc7ebf84ae7a412be049820b4d86d77620f204a041697b0494669b1742c5",
            "da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092"
        )
        Urls   = @(
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile.onnx",
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.4.0/onnx/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile_infer.onnx",
            "https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_rec_onnx/resolve/main/inference.onnx"
        )
    },
    @{
        Name   = "ppocrv5_dict.txt"
        Sha256 = @("d1979e9f794c464c0d2e0b70a7fe14dd978e9dc644c0e71f14158cdf8342af1b")
        Urls   = @(
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile/ppocrv5_dict.txt",
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.4.0/paddle/PP-OCRv5/rec/ch_PP-OCRv5_rec_mobile_infer/ppocrv5_dict.txt",
            "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/dict/ppocrv5_dict.txt"
        )
    },
    @{
        Name   = "ch_PP-OCRv4_rec_mobile.onnx"
        Sha256 = @("48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b")
        Urls   = @(
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx",
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.5.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_infer.onnx",
            "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx"
        )
    },
    @{
        Name   = "ppocr_keys_v1.txt"
        Sha256 = @(
            "28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7",
            "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492"
        )
        Urls   = @(
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile/ppocr_keys_v1.txt",
            "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.5.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_infer/ppocr_keys_v1.txt",
            "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/ppocr_keys_v1.txt"
        )
    }
)

function Test-HashMatch([string]$Path, [string[]]$Expected) {
    if (-not (Test-Path $Path)) { return $false }
    $actual = (Get-FileHash -Path $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    return $Expected -contains $actual
}

foreach ($asset in $assets) {
    $dest = Join-Path $TargetDir $asset.Name
    if (Test-HashMatch -Path $dest -Expected $asset.Sha256) {
        Write-Host "[OK] $($asset.Name) already verified."
        continue
    }

    $tmp = "$dest.tmp"
    $downloaded = $false
    foreach ($url in $asset.Urls) {
        for ($attempt = 1; $attempt -le 3; $attempt++) {
            Write-Host "[DL] $($asset.Name) (try $attempt/3) <- $url"
            try {
                Invoke-WebRequest -Uri $url -OutFile $tmp -TimeoutSec 90
                if (Test-HashMatch -Path $tmp -Expected $asset.Sha256) {
                    Move-Item -Path $tmp -Destination $dest -Force
                    $downloaded = $true
                    break
                } else {
                    $badHash = (Get-FileHash -Path $tmp -Algorithm SHA256).Hash.ToLowerInvariant()
                    Write-Warning "SHA-256 mismatch for $url ($badHash)"
                    Remove-Item -Path $tmp -Force -ErrorAction SilentlyContinue
                    break
                }
            } catch {
                Write-Warning "Download failed from ${url} (attempt $attempt/3): $_"
                Remove-Item -Path $tmp -Force -ErrorAction SilentlyContinue
                if ($attempt -lt 3) {
                    Start-Sleep -Seconds ([math]::Pow(2, $attempt))
                }
            }
        }
        if ($downloaded) {
            break
        }
    }

    if (-not $downloaded) {
        throw "Failed to download and verify $($asset.Name) from all mirrors."
    }
    Write-Host "[OK] Verified $($asset.Name) ($((Get-Item $dest).Length) bytes)"
}
