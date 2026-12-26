// The wiki as it starts.
const TREE = [["General", true, ["welcome", "contacts"]], ["Visiting", true, ["opening", "rooms"]], ["Library", false, ["borrowing", "returns"]]];
const PAGES = {
  welcome: { title: "Welcome", text: "This wiki holds what staff and volunteers need to know.\n\nPick a page from the tree on the left." },
  contacts: { title: "Who to ask", text: "Rotas: Priya.\n\nKeys and alarms: Sam.\n\nOrders for the kitchen: Theo." },
  opening: { title: "Opening hours", text: "The building opens at 09:00 every day except Sunday.\n\nThe reading room is open until 18:00 from Monday to Wednesday, until 19:00 on Thursdays and until 17:00 on Fridays.\n\nThe café closes at 16:00.\n\nTo ask about a visit, ring the front desk on extension 241." },
  rooms: { title: "Room bookings", text: "The small room seats 8 and the hall seats 60.\n\nBook at the front desk at least two days ahead. The hall must be left by 19:00." },
  borrowing: { title: "Borrowing books", text: "Anyone with a member's card may borrow.\n\nMembers may borrow up to four books at a time, each for three weeks.\n\nUp to four films may be borrowed for one week." },
  returns: { title: "Returns and fines", text: "Return books at the desk or through the slot by the door.\n\nLate books cost 20 pence a day, up to 4 pounds." },
};
