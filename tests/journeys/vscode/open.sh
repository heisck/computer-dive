# VS Code with a profile of its own, without its chat side bar and sign-in, on the project folder: open.sh RUN DOCUMENTS
mkdir -p "$1/vs/User"
echo '{"chat.disableAIFeatures": true, "workbench.secondarySideBar.defaultVisibility": "hidden", "workbench.startupEditor": "none", "telemetry.telemetryLevel": "off", "update.mode": "none", "window.restoreWindows": "none"}' > "$1/vs/User/settings.json"
exec code --wait "--user-data-dir=$1/vs" "--extensions-dir=$1/vsx" --disable-workspace-trust --skip-welcome --password-store=basic "$2/project"
