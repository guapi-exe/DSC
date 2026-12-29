# BusyBox and POSIX sh. The only parameter is a validated absolute mount path.
export LC_ALL=C
awk '
/^cpu[0-9]+ / {
  id=substr($1,4); total=$2+$3+$4+$6+$7+$8+$9
  printf "node_cpu_seconds_total{cpu=\"%s\",mode=\"busy\"} %.0f\n",id,total
  printf "node_cpu_seconds_total{cpu=\"%s\",mode=\"idle\"} %s\n",id,$5
}
/^btime / { print "node_boot_time_seconds",$2 }
' /proc/stat || exit 2
awk '/^MemTotal:|^MemAvailable:/ { sub(":", "", $1); printf "node_memory_%s_bytes %.0f\n",$1,$2*1024 }' /proc/meminfo
awk '{ print "node_load1",$1; print "node_load5",$2; print "node_load15",$3 }' /proc/loadavg
date '+node_time_seconds %s'
awk 'NR>2 && $1 ~ /^[a-zA-Z0-9_.-]+:$/ {
  sub(":$","",$1)
  printf "node_network_receive_bytes_total{device=\"%s\"} %s\n",$1,$2
  printf "node_network_transmit_bytes_total{device=\"%s\"} %s\n",$1,$10
}' /proc/net/dev
df -Pk "$mount" 2>/dev/null | awk -v m="$mount" 'NR==2 && $2 ~ /^[0-9]+$/ && $4 ~ /^[0-9]+$/ && $6==m {
  printf "node_filesystem_size_bytes{mountpoint=\"%s\"} %.0f\n",m,$2*1024
  printf "node_filesystem_avail_bytes{mountpoint=\"%s\"} %.0f\n",m,$4*1024
}'
