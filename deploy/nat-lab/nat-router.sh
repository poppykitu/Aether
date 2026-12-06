#!/bin/sh
set -eu

sysctl -w net.ipv4.ip_forward=1 >/dev/null 2>&1 || true

WAN_IF=$(ip -o -4 addr show | awk '/172\.28\.0\./ {print $2; exit}')
LAN_IF=$(ip -o -4 addr show | awk '!/127\.0\.0\.1/ && !/172\.28\.0\./ {print $2; exit}')
NAT_MODE="${NAT_MODE:-symmetric_random}"

echo "[NAT-ROUTER] WAN_IF=${WAN_IF} LAN_IF=${LAN_IF} NAT_MODE=${NAT_MODE}"

iptables -F
iptables -t nat -F
iptables -P FORWARD DROP

# Strict NAT filtering: only allow outbound LAN->WAN and established/related return traffic
iptables -A FORWARD -i "$LAN_IF" -o "$WAN_IF" -j ACCEPT
iptables -A FORWARD -i "$WAN_IF" -o "$LAN_IF" -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT

case "$NAT_MODE" in
  symmetric_random)
    iptables -t nat -A POSTROUTING -o "$WAN_IF" -j MASQUERADE --random-fully
    ;;
  cone)
    iptables -t nat -A POSTROUTING -o "$WAN_IF" -j MASQUERADE
    ;;
  *)
    echo "[NAT-ROUTER] Unknown NAT_MODE=$NAT_MODE, defaulting to symmetric_random"
    iptables -t nat -A POSTROUTING -o "$WAN_IF" -j MASQUERADE --random-fully
    ;;
esac

echo "[NAT-ROUTER] Active NAT rules:"
iptables -t nat -L POSTROUTING -n -v

# Keep container alive
exec tail -f /dev/null
