#!/bin/bash
set -euo pipefail

cleanup() {
  for ns in aether_wan aether_natsym aether_natcone aether_psym aether_psym2 aether_pcone; do
    ip netns del "$ns" 2>/dev/null || true
  done
  ip link del br_aether_wan 2>/dev/null || true
}
trap cleanup EXIT
cleanup

echo "=== [1/4] Creating Linux Network Namespaces & veth topology ==="
for ns in aether_wan aether_natsym aether_natcone aether_psym aether_psym2 aether_pcone; do
  ip netns add "$ns"
  ip netns exec "$ns" ip link set lo up
done

# Create WAN bridge in root ns? Better: put br_wan inside aether_wan!
ip link add v_sym_wan type veth peer name v_wan_sym
ip link add v_cone_wan type veth peer name v_wan_cone
ip link add v_psym_lan type veth peer name v_natsym_lan
ip link add v_psym2_lan type veth peer name v_natsym_lan2

ip link set v_wan_sym netns aether_wan
ip link set v_wan_cone netns aether_wan
ip link set v_sym_wan netns aether_natsym
ip link set v_natsym_lan netns aether_natsym
ip link set v_natsym_lan2 netns aether_natsym
ip link set v_cone_wan netns aether_pcone
ip link set v_psym_lan netns aether_psym
ip link set v_psym2_lan netns aether_psym2

# Configure WAN bridge inside aether_wan with two STUN IPs: 10.99.0.2 and 10.99.0.3
ip netns exec aether_wan sh -c '
  ip link add br_wan type bridge
  ip link set br_wan up
  ip addr add 10.99.0.2/24 dev br_wan
  ip addr add 10.99.0.3/24 dev br_wan
  ip link set v_wan_sym master br_wan up
  ip link set v_wan_cone master br_wan up
'

# Configure Symmetric NAT router (iptables --random-fully + strict filtering)
ip netns exec aether_natsym sh -c '
  sysctl -w net.ipv4.ip_forward=1 >/dev/null
  ip addr add 10.99.0.10/24 dev v_sym_wan
  ip link set v_sym_wan up
  ip link add br_sym type bridge
  ip link set br_sym up
  ip addr add 10.99.10.254/24 dev br_sym
  ip link set v_natsym_lan master br_sym up
  ip link set v_natsym_lan2 master br_sym up

  iptables -F
  iptables -t nat -F
  iptables -P FORWARD DROP
  iptables -A FORWARD -i br_sym -o v_sym_wan -j ACCEPT
  iptables -A FORWARD -i v_sym_wan -o br_sym -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
  iptables -t nat -A POSTROUTING -o v_sym_wan -j MASQUERADE --random-fully
'

# Put aether_pcone directly on WAN (Full-Cone / UPnP peer) so its conntrack isn't poisoned by PREROUTING
ip netns exec aether_pcone sh -c '
  ip addr add 10.99.0.20/24 dev v_cone_wan
  ip link set v_cone_wan up
  ip route add default via 10.99.0.2
'

# Configure symmetric peers
ip netns exec aether_psym sh -c '
  ip addr add 10.99.10.10/24 dev v_psym_lan
  ip link set v_psym_lan up
  ip route add default via 10.99.10.254
'
ip netns exec aether_psym2 sh -c '
  ip addr add 10.99.10.20/24 dev v_psym2_lan
  ip link set v_psym2_lan up
  ip route add default via 10.99.10.254
'

cat > /tmp/aether_wsl_probe.py << 'PY'
import os, random, select, socket, struct, sys, time

STUN1 = ("10.99.0.2", 3478)
STUN2 = ("10.99.0.3", 3479)

def run_stun(ip, port):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind((ip, port))
    while True:
        data, addr = s.recvfrom(512)
        if len(data) >= 20 and data[:2] == b"\x00\x01":
            tx = data[8:20]
            # Reply with simple XOR-less mapped ip:port in payload for test probe
            resp = b"\x01\x01\x00\x00\x21\x12\xa4\x42" + tx + socket.inet_aton(addr[0]) + struct.pack("!H", addr[1])
            s.sendto(resp, addr)

def query_stun(sock, srv):
    tx = os.urandom(12)
    req = b"\x00\x01\x00\x00\x21\x12\xa4\x42" + tx
    sock.sendto(req, srv)
    sock.settimeout(1.5)
    data, _ = sock.recvfrom(512)
    ip = socket.inet_ntoa(data[20:24])
    port = struct.unpack("!H", data[24:26])[0]
    return (ip, port)

def profile(sock):
    m1 = query_stun(sock, STUN1)
    m2 = query_stun(sock, STUN2)
    nat = "Cone" if m1 == m2 else "Symmetric"
    return nat, m1, m2

def run_cone_peer(result_file, peer_pub_ip):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("0.0.0.0", 0))
    nat, m1, m2 = profile(s)
    print(f"[CONE-PEER] Profiled NAT={nat} STUN1={m1} STUN2={m2}", flush=True)
    with open(result_file, "w") as f:
        f.write(f"{m1[0]}:{m1[1]}\n")
    # Wait slightly so sym peer allocates its 64 MASQUERADE ports cleanly first
    time.sleep(0.5)
    # Sweep deterministically through 3500 random ports (~97% Birthday Paradox collision with 64 sockets)
    targets = [(peer_pub_ip, random.randint(1024, 65535)) for _ in range(3500)]
    s.setblocking(False)
    t0 = time.time()
    cursor = 0
    batch = 50
    while time.time() - t0 < 8.0:
        end = min(cursor + batch, len(targets))
        for t in targets[cursor:end]:
            try: s.sendto(b"AETHER_PING", t)
            except OSError: pass
        cursor = 0 if end >= len(targets) else end
        r, _, _ = select.select([s], [], [], 0.015)
        if r:
            data, addr = s.recvfrom(256)
            if data in (b"AETHER_PING", b"AETHER_PONG"):
                s.sendto(b"AETHER_PONG", addr)
                print(f"[CONE-PEER] PUNCH_OK remote={addr} elapsed_ms={int((time.time()-t0)*1000)}", flush=True)
                return 0
    print("[CONE-PEER] PUNCH_FAIL", flush=True)
    return 1

def run_sym_peer(cone_file):
    s0 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s0.bind(("0.0.0.0", 0))
    nat, m1, m2 = profile(s0)
    print(f"[SYM-PEER] Profiled NAT={nat} STUN1={m1} STUN2={m2} (delta={m2[1]-m1[1]})", flush=True)
    while not os.path.exists(cone_file):
        time.sleep(0.05)
    ip, port = open(cone_file).read().strip().split(":")
    cone_addr = (ip, int(port))
    # Birthday paradox: 64 sockets probing cone_addr
    socks = [s0]
    for _ in range(63):
        sk = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sk.bind(("0.0.0.0", 0))
        sk.setblocking(False)
        socks.append(sk)
    s0.setblocking(False)
    t0 = time.time()
    while time.time() - t0 < 8.0:
        for sk in socks:
            try: sk.sendto(b"AETHER_PING", cone_addr)
            except OSError: pass
        r, _, _ = select.select(socks, [], [], 0.05)
        for sk in r:
            data, addr = sk.recvfrom(256)
            if data in (b"AETHER_PING", b"AETHER_PONG"):
                sk.sendto(b"AETHER_PONG", addr)
                print(f"[SYM-PEER] PUNCH_OK local={sk.getsockname()} remote={addr} elapsed_ms={int((time.time()-t0)*1000)}", flush=True)
                return 0
    print("[SYM-PEER] PUNCH_FAIL", flush=True)
    return 1

cmd = sys.argv[1]
if cmd == "stun1":
    run_stun("10.99.0.2", 3478)
elif cmd == "stun2":
    run_stun("10.99.0.3", 3479)
elif cmd == "cone":
    sys.exit(run_cone_peer(sys.argv[2], sys.argv[3]))
elif cmd == "sym":
    sys.exit(run_sym_peer(sys.argv[2]))
PY

echo "=== [2/4] Starting STUN1 (10.99.0.2:3478) & STUN2 (10.99.0.3:3479) in aether_wan ==="
ip netns exec aether_wan python3 /tmp/aether_wsl_probe.py stun1 &
P_STUN1=$!
ip netns exec aether_wan python3 /tmp/aether_wsl_probe.py stun2 &
P_STUN2=$!
sleep 0.5

echo "=== [3/4] Running Cone <-> Symmetric Random (Linux kernel iptables --random-fully) ==="
rm -f /tmp/aether_cone_addr.txt
ip netns exec aether_pcone python3 /tmp/aether_wsl_probe.py cone /tmp/aether_cone_addr.txt 10.99.0.10 &
P_CONE=$!
ip netns exec aether_psym python3 /tmp/aether_wsl_probe.py sym /tmp/aether_cone_addr.txt &
P_SYM=$!

RC_CONE=0
wait $P_CONE || RC_CONE=$?
RC_SYM=0
wait $P_SYM || RC_SYM=$?

echo "=== [4/4] Kernel iptables --random-fully NAT conntrack sample ==="
ip netns exec aether_natsym iptables -t nat -L POSTROUTING -n -v | head -n 6

kill $P_STUN1 $P_STUN2 2>/dev/null || true
echo "Summary: cone_exit=$RC_CONE sym_exit=$RC_SYM"
exit $((RC_CONE + RC_SYM))
