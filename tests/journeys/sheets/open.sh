# Calc with a profile of its own, and without what it would greet a new one with: open.sh RUN DOCUMENTS
mkdir -p "$1/lo/user"
now=$(date +%s); put() { echo "<item oor:path=\"/org.openoffice.$1\"><prop oor:name=\"$2\" oor:op=\"fuse\"><value>$3</value></prop></item>"; }
{
  echo '<?xml version="1.0" encoding="UTF-8"?><oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">'
  put Office.Common/Misc FirstRun false; put Office.Common/Misc ShowTipOfTheDay false; put Office.Common/Misc LastTimeDonateShown "$now"; put Office.Common/Misc LastTimeGetInvolvedShown "$now"
  put Setup/Product ooSetupLastVersion "$(libreoffice --version | sed 's/^LibreOffice \([0-9]*\.[0-9]*\).*/\1/')"
  echo '</oor:items>'
} > "$1/lo/user/registrymodifications.xcu"
exec libreoffice "-env:UserInstallation=file://$1/lo" --norestore "$2/regions.fods"
