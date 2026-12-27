package stun

import (
	"encoding/binary"
	"log"
	"net"
	"strconv"
	"strings"
)

const Magic = "SCVPSTUN"
const stunCookie = 0x2112A442

// 极简UDP STUN: 同时支持自研文本协议和标准RFC5389 Binding
func ListenAndServe(port string) ([]net.PacketConn, error) {
	var conns []net.PacketConn

	v4, err := net.ListenPacket("udp4", ":"+port)
	if err != nil {
		return nil, err
	}
	conns = append(conns, v4)
	log.Printf("[SCVLAN][STUN] udp4 listening on %s", v4.LocalAddr())
	go serve(v4)

	v6, err := net.ListenPacket("udp6", ":"+port)
	if err != nil {
		log.Printf("[SCVLAN][STUN][WARN] udp6 disabled: %v", err)
	} else {
		conns = append(conns, v6)
		log.Printf("[SCVLAN][STUN] udp6 listening on %s", v6.LocalAddr())
		go serve(v6)
	}
	return conns, nil
}

func serve(c net.PacketConn) {
	buf := make([]byte, 512)
	for {
		n, addr, err := c.ReadFrom(buf)
		if err != nil {
			return
		}
		data := buf[:n]
		if strings.HasPrefix(string(data), Magic) {
			ip, port := splitAddr(addr)
			reply := Magic + " " + ip + " " + strconv.Itoa(port)
			_, _ = c.WriteTo([]byte(reply), addr)
			continue
		}
		// 标准STUN Binding Request
		if n >= 20 && data[0] == 0x00 && data[1] == 0x01 &&
			binary.BigEndian.Uint32(data[4:8]) == stunCookie {
			if resp := buildBindingResponse(data, addr); resp != nil {
				_, _ = c.WriteTo(resp, addr)
			}
		}
	}
}

func buildBindingResponse(req []byte, addr net.Addr) []byte {
	ipStr, port := splitAddr(addr)
	ip := net.ParseIP(ipStr)
	if ip == nil {
		return nil
	}
	cookie := make([]byte, 4)
	binary.BigEndian.PutUint32(cookie, stunCookie)
	txid := req[8:20]

	var family byte
	var xaddr []byte
	if ip4 := ip.To4(); ip4 != nil {
		family = 0x01
		xaddr = make([]byte, 4)
		for i := 0; i < 4; i++ {
			xaddr[i] = ip4[i] ^ cookie[i]
		}
	} else if ip16 := ip.To16(); ip16 != nil {
		family = 0x02
		xaddr = make([]byte, 16)
		for i := 0; i < 16; i++ {
			key := cookie[i%4]
			if i >= 4 {
				key = txid[i-4]
			}
			xaddr[i] = ip16[i] ^ key
		}
	} else {
		return nil
	}

	xport := uint16(port) ^ 0x2112
	attr := make([]byte, 8+len(xaddr))
	binary.BigEndian.PutUint16(attr[0:2], 0x0020) // XOR-MAPPED-ADDRESS
	binary.BigEndian.PutUint16(attr[2:4], uint16(4+len(xaddr)))
	attr[4] = 0
	attr[5] = family
	binary.BigEndian.PutUint16(attr[6:8], xport)
	copy(attr[8:], xaddr)

	resp := make([]byte, 20+len(attr))
	binary.BigEndian.PutUint16(resp[0:2], 0x0101) // Binding Success Response
	binary.BigEndian.PutUint16(resp[2:4], uint16(len(attr)))
	copy(resp[4:8], cookie)
	copy(resp[8:20], txid)
	copy(resp[20:], attr)
	return resp
}

func splitAddr(addr net.Addr) (string, int) {
	if ua, ok := addr.(*net.UDPAddr); ok {
		return ua.IP.String(), ua.Port
	}
	host, p, err := net.SplitHostPort(addr.String())
	if err != nil {
		return host, 0
	}
	port, _ := strconv.Atoi(p)
	return host, port
}
