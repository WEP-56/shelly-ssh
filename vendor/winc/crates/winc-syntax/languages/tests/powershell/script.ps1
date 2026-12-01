# comment
<# block
   comment #>
$name = "world $env:USER $(Get-Date)"
Write-Host 'single $no' `n
$text = @"
here $name
"@
