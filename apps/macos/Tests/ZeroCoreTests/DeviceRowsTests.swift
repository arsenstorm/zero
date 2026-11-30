import Foundation
import Testing
@testable import ZeroCore

private typealias Member = DeviceRows.Member
private typealias Device = DeviceRows.Device

private func joined(_ mac: String, _ name: String) -> JoinedMac { JoinedMac(relay: "wss://r", mac: mac, key: Data(), name: name) }

private func rows(
    members: [Member] = [], devices: [Device] = [], joined: [JoinedMac] = [], showing: String? = nil,
    waiting: [DeviceRows.Waiting] = []
) -> [DeviceRows.Row] {
    DeviceRows.rows(members: members, devices: devices, joined: joined, showing: showing, waiting: waiting, thisMac: "MacBook Pro")
}

@Test func aMacInTheNetworkPairedAndJoinedTheOldWayIsOneRow() {
    let list = rows(
        members: [
            Member(machine: "aa", name: "MacBook Pro", me: true, linked: false, mac: "m-me"),
            Member(machine: "bb", name: "Mac mini", me: false, linked: true, mac: "m-mini"),
        ],
        devices: [Device(key: "k1", name: "Mac mini (old)", kind: .mac, mac: "m-mini", online: false)],
        joined: [joined("m-mini", "Mac mini")])
    #expect(list.map(\.name) == ["MacBook Pro", "Mac mini"])
    let mini = list[1]
    #expect((mini.member, mini.device, mini.joined) == ("bb", "k1", "m-mini"))
    #expect(mini.detail == "Connected")
}

@Test func aMacDeviceWithNoMacIdIsARowOfItsOwn() {
    let list = rows(
        members: [Member(machine: "bb", name: "Mac mini", me: false, linked: true, mac: "m-mini")],
        devices: [Device(key: "k1", name: "Mac mini", kind: .mac, mac: nil, online: true)])
    #expect(list.count == 3)
    #expect(list.filter { $0.name == "Mac mini" }.map(\.detail).sorted() == ["Connected", "Not in this network yet"])
}

@Test func secondLinesKeepOneOrderOfPrecedence() {
    let list = rows(
        members: [
            Member(machine: "aa", name: nil, me: true, linked: false, mac: "m-me"),
            Member(machine: "bb", name: "B", me: false, linked: true, mac: "m-b"),
            Member(machine: "cc", name: "C", me: false, linked: false, mac: nil),
        ],
        devices: [
            Device(key: "p1", name: "iPhone", kind: .phone, mac: nil, online: true),
            Device(key: "p2", name: "iPad", kind: .phone, mac: nil, online: false),
            Device(key: "k4", name: "D", kind: .mac, mac: "m-d", online: true),
        ],
        joined: [joined("m-b", "B"), joined("m-e", "E")], showing: "m-b")
    let detail = Dictionary(uniqueKeysWithValues: list.map { ($0.name, $0.detail) })
    #expect(detail["MacBook Pro"] == "This Mac")
    #expect(detail["B"] == "Its tasks show here")
    #expect(detail["C"] == "Not connected")
    #expect(detail["D"] == "Not in this network yet")
    #expect(detail["E"] == "Not in this network yet")
    #expect(detail["iPhone"] == "Connected")
    #expect(detail["iPad"] == "Not connected")
}

@Test func thisMacIsListedWithNoNetwork() {
    let list = rows(devices: [Device(key: "p1", name: "iPhone", kind: .phone, mac: nil, online: true)])
    #expect(list.map(\.name) == ["MacBook Pro", "iPhone"])
    #expect(list[0].me && list[0].member == nil && list[0].detail == "This Mac")
}

@Test func thisMacThenMacsThenPhonesEachByNameThenId() {
    let list = rows(
        members: [
            Member(machine: "zz", name: "alpha", me: false, linked: true, mac: nil),
            Member(machine: "aa", name: "Zed", me: true, linked: false, mac: nil),
            Member(machine: "cc", name: "Beta", me: false, linked: false, mac: nil),
            Member(machine: "bb", name: "Beta", me: false, linked: true, mac: nil),
        ],
        devices: [
            Device(key: "p2", name: "Air", kind: .phone, mac: nil, online: true),
            Device(key: "p1", name: "air", kind: .phone, mac: nil, online: true),
        ],
        joined: [joined("m-x", "Gamma")])
    #expect(list.map(\.id) == ["member:aa", "member:zz", "member:bb", "member:cc", "mac:m-x", "device:p1", "device:p2"])
}

@Test func aMemberWithNoNameIsCalledByItsIdUntilItSaysOne() {
    let list = rows(members: [Member(machine: "abcdef0123", name: "", me: false, linked: false, mac: nil)])
    #expect(list.last?.name == "Mac abcdef")
}

@Test func aMacWaitingForItsCodeCheckedIsARowInItsMacPlace() {
    let list = rows(
        members: [Member(machine: "bb", name: "Mac mini", me: false, linked: true, mac: nil)],
        devices: [Device(key: "p1", name: "iPhone", kind: .phone, mac: nil, online: true)],
        waiting: [
            DeviceRows.Waiting(id: "w1", name: nil, machine: "abcdef99", network: true, check: "482913"),
            DeviceRows.Waiting(id: "w2", name: "Studio", machine: nil, network: false, check: "123456"),
        ])
    #expect(list.map(\.name) == ["MacBook Pro", "Mac abcdef", "Mac mini", "Studio", "iPhone"])
    let waiting = list.filter { $0.waiting != nil }
    #expect(waiting.map(\.detail) == ["Waiting for you to check its code", "Waiting for you to check its code"])
    #expect(waiting.map { $0.waiting?.id } == ["w1", "w2"])
}

@Test func aPhoneInTheNetworkAndPairedTheOldWayIsOneRow() {
    let list = rows(
        members: [
            Member(machine: "aa", name: "MacBook Pro", me: true, linked: false, mac: "m-me"),
            Member(machine: "pp", name: "iPhone 17 Pro", me: false, linked: false, mac: nil, kind: .phone, device: "t1"),
            Member(machine: "qq", name: nil, me: false, linked: true, mac: nil, kind: .phone, device: nil),
        ],
        devices: [
            Device(key: "t1", name: "iPhone (old)", kind: .phone, mac: nil, online: true),
            Device(key: "t2", name: "iPad", kind: .phone, mac: nil, online: false),
        ])
    #expect(list.map(\.name) == ["MacBook Pro", "A phone", "iPad", "iPhone 17 Pro"])
    let phone = list[3]
    #expect((phone.kind, phone.member, phone.device) == (.phone, "pp", "t1"))
    #expect(phone.detail == "Connected", "linked through the network or its old pairing")
    #expect((list[1].kind, list[1].member, list[1].detail) == (.phone, "qq", "Connected"))
    #expect((list[2].member, list[2].detail) == (nil, "Not connected"))
}
