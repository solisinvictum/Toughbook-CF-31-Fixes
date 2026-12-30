# Lets Qt programs draw sharp below 100 % scale, see cf31-display.
if [ -e /var/lib/cf31-display/enabled ] && [ -r /var/lib/cf31-display/qt/libQt6WaylandClient.so.6 ]; then
    export LD_LIBRARY_PATH="/var/lib/cf31-display/qt${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
