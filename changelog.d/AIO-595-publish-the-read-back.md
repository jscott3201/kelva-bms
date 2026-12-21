---
section: Fixed
---
- After a write, the BACnet driver hands what it read back of the slot to the point as an ordinary
  sample, with the device's flags and unit and the time at which that read began, so the point shows the
  new value without waiting for the next poll. When `apply` returns, the stream of every point collected
  at that place holds that sample or a newer one, or its reader has taken it; the latest-value table
  judges it like any other sample and refuses it when it already holds something newer. The flags come in
  one more request after the read back, together with the device's name: three requests on a device that
  reads one property at a time. Nothing is handed on, and no such request is sent, when that read did not
  confirm the device, to a point that is down, not read yet or not watched, or while anything newer is
  known of the device; nothing is handed on either when the flags do not come. A down mark the driver
  tells later is not dated before that sample, so another device that a scan found meanwhile still takes
  the point down. A release reads back for command authority alone and sends exactly the requests it sent
  before, so a mass release keeps its pace; the value it leaves comes with the next regular read. What
  command authority is told of an order is unchanged (AIO-595).
