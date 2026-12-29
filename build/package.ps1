# Add the app icon to the new local Windows executable before copying it to dist.
$ErrorActionPreference='Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    & .\dev.ps1 build --release --locked --offline
    if ($LASTEXITCODE) { throw 'Release build failed' }
    New-Item -ItemType Directory -Force dist | Out-Null
    $target=Join-Path $PWD 'target\tianmark-release.exe'
    Copy-Item target\release\tianmark.exe $target -Force
    if (-not ('TianMarkResources' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TianMarkResources {
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode, SetLastError=true)]
    public static extern IntPtr BeginUpdateResource(string path,bool deleteExisting);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode, SetLastError=true)]
    public static extern bool UpdateResource(IntPtr handle,IntPtr kind,IntPtr name,ushort lang,byte[] data,uint length);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode, SetLastError=true)]
    public static extern bool EndUpdateResource(IntPtr handle,bool discard);
}
'@
    }
    $ico=[IO.File]::ReadAllBytes("$PWD\assets\tianmark.ico")
    $count=[BitConverter]::ToUInt16($ico,4)
    $group=[byte[]]::new(6+14*$count)
    [Array]::Copy($ico,$group,6)
    $handle=[TianMarkResources]::BeginUpdateResource($target,$false)
    if ($handle -eq [IntPtr]::Zero){throw 'Resource open failed'}
    $discard=$true
    try {
        for ($i=0;$i -lt $count;$i++){
            $from=6+16*$i
            $to=6+14*$i
            [Array]::Copy($ico,$from,$group,$to,12)
            $group[$to+12]=$i+1
            $size=[BitConverter]::ToUInt32($ico,$from+8)
            $offset=[BitConverter]::ToUInt32($ico,$from+12)
            $img=[byte[]]::new($size)
            [Array]::Copy($ico,$offset,$img,0,$size)
            if(![TianMarkResources]::UpdateResource($handle,3,($i+1),0,$img,$size)){throw 'Writing icon failed'}
        }
        if(![TianMarkResources]::UpdateResource($handle,14,1,0,$group,$group.Length)){throw 'Writing icon group failed'}
        $discard=$false
    }finally{
        if(![TianMarkResources]::EndUpdateResource($handle,$discard)){throw 'Updating resources failed'}
    }
    Copy-Item $target .\dist\TianMark.exe -Force
    Copy-Item -LiteralPath .\LICENSE -Destination .\dist\LICENSE -Force
    Get-Item .\dist\TianMark.exe
}finally{Pop-Location}
