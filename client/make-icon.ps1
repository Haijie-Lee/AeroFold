Add-Type -AssemblyName System.Drawing
$b = New-Object System.Drawing.Bitmap 1024, 1024
$g = [System.Drawing.Graphics]::FromImage($b)
$g.Clear([System.Drawing.Color]::FromArgb(255, 0, 94, 184))
$f = New-Object System.Drawing.Font("Segoe UI", 280, [System.Drawing.FontStyle]::Bold)
$g.DrawString("AF", $f, [System.Drawing.Brushes]::White, 180, 300)
$b.Save("client/app-icon.png", [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$b.Dispose()
